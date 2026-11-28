// A/V sync measurement. Needs a QA instance (CDP 9471) whose target is the ffplay sync window:
//   ffplay -window_title OrbitMomentsSyncWindow -volume 8 -f lavfi -i "<graph from qa/README.md>"
// The window flashes white and beeps at the same moment every 2 s. The script saves a clip, finds each
// flash (frame brightness) and each beep (1 kHz level) and prints how far the sound lags the picture.
// `node qa/av-sync.cjs clip.mp4 ...` analyses existing clips instead.
const path = require("path");
const fs = require("fs");
const { spawnSync } = require("child_process");

const CLIPS = process.env.QA_CLIPS;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function flashes(file) {
  const r = spawnSync("ffmpeg", ["-hide_banner", "-i", file, "-map", "0:v:0", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.YAVG", "-f", "null", "-"], { encoding: "utf8", maxBuffer: 1 << 26 });
  const out = [];
  let t = null, prev = 0;
  for (const line of r.stderr.split(/\r?\n/)) {
    const m = /pts_time:([\d.]+)/.exec(line);
    if (m) t = Number(m[1]);
    const y = /YAVG=([\d.]+)/.exec(line);
    if (y && t !== null) {
      const v = Number(y[1]);
      if (v > 100 && prev <= 100) out.push(t);
      prev = v;
    }
  }
  return out;
}

function beeps(file) {
  // the 1 kHz beep only (other system audio may be playing): band-pass, then find where the level
  // rises above 40 % of its maximum and stays there for at least 40 ms
  const r = spawnSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-i", file, "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-af", "bandpass=f=1000:width_type=h:width=60,bandpass=f=1000:width_type=h:width=60", "-f", "f32le", "-"], { maxBuffer: 1 << 28 });
  const buf = r.stdout;
  const win = 96; // 2 ms windows
  const peaks = [];
  for (let i = 0; i + win <= buf.length / 4; i += win) {
    let p = 0;
    for (let j = i; j < i + win; j++) p = Math.max(p, Math.abs(buf.readFloatLE(j * 4)));
    peaks.push(p);
  }
  const thr = 0.4 * Math.max(...peaks);
  const out = [];
  let last = -10;
  for (let k = 1; k + 20 < peaks.length; k++) {
    const t = (k * win) / 48000;
    if (peaks[k] > thr && peaks[k - 1] <= thr && t - last > 1 && peaks.slice(k, k + 20).every((x) => x > thr * 0.5)) { out.push(t); last = t; }
  }
  return out;
}

function measure(file) {
  const v = flashes(file), a = beeps(file);
  const pairs = [];
  for (const tv of v) {
    const ta = a.reduce((best, x) => (Math.abs(x - tv) < Math.abs(best - tv) ? x : best), Infinity);
    if (Math.abs(ta - tv) < 0.5) pairs.push((ta - tv) * 1000);
  }
  const sorted = [...pairs].sort((x, y) => x - y);
  const median = sorted.length ? sorted[Math.floor(sorted.length / 2)] : NaN;
  return { clip: path.basename(file), flashes: v.length, beeps: a.length, pairs: pairs.map((x) => Math.round(x)), medianMs: Math.round(median) };
}

const report = (r) => {
  console.log(JSON.stringify(r));
  console.log(`sound ${r.medianMs >= 0 ? "lags" : "leads"} the picture by ${Math.abs(r.medianMs)} ms (median of ${r.pairs.length})`);
};

(async () => {
  if (process.argv.length > 2) { process.argv.slice(2).forEach((f) => report(measure(f))); return; }
  const { chromium } = require(process.env.PLAYWRIGHT_CORE || "playwright-core");
  const browser = await chromium.connectOverCDP("http://127.0.0.1:9471");
  const p = browser.contexts()[0].pages().find((x) => x.url().startsWith("https://moments.app/"));
  await p.waitForFunction(() => { const s = window.__momentsTest?.state.status; return s && s.running && s.bufferedSeconds >= 12; }, null, { timeout: 60000 });
  const before = new Set(fs.readdirSync(CLIPS));
  await p.evaluate(() => window.__momentsTest.call("saveClip"));
  let name;
  for (let i = 0; i < 100 && !name; i++) { await sleep(300); name = fs.readdirSync(CLIPS).find((f) => f.endsWith(".mp4") && !before.has(f)); }
  await sleep(1000);
  const offset = (await p.evaluate(() => window.__momentsTest.state.settings.audioOffsetMs)) || 0;
  await browser.close();
  report({ ...measure(path.join(CLIPS, name)), audioOffsetMs: offset });
})().catch((e) => { console.error(e); process.exit(2); });
