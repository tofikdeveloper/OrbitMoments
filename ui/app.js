"use strict";
(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];

  // ---------- bridge ----------
  const pending = new Map();
  let seq = 0;
  const handlers = {};
  window.__moments = {
    reply(id, value) { const r = pending.get(id); if (r) { pending.delete(id); r(value); } },
    push(name, data) { if (handlers[name]) handlers[name](data); },
  };
  const call = (cmd, args = {}) => new Promise((resolve) => {
    const id = ++seq;
    pending.set(id, resolve);
    window.ipc.postMessage(JSON.stringify({ id, cmd, args }));
  });

  // ---------- state ----------
  const state = {
    settings: null, status: {}, info: {}, clips: [], collections: [],
    tab: "all", game: "", query: "", sort: localStorage.getItem("sort") || "new",
    current: null, windows: [], mics: [], outputs: [], lang: "en",
  };

  // ---------- i18n ----------
  const t = (key, vars = {}) => {
    const dict = I18N[state.lang] || I18N.en;
    let s = dict[key] ?? I18N.en[key] ?? key;
    for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, v);
    return s;
  };
  function translate() {
    document.documentElement.lang = state.lang;
    $$("[data-t]").forEach((el) => { el.textContent = t(el.dataset.t); });
    $$("[data-tp]").forEach((el) => { el.placeholder = t(el.dataset.tp); });
    $$("[data-tt]").forEach((el) => { el.title = t(el.dataset.tt); el.setAttribute("aria-label", el.title); });
  }

  // ---------- icons ----------
  const P = {
    film: '<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M7 4v16M17 4v16M3 9h4M3 15h4M17 9h4M17 15h4"/>',
    aperture: '<rect x="3" y="3" width="18" height="18" rx="5"/><circle cx="16" cy="8" r="1.6" fill="currentColor"/><path d="M7 9v6h6"/>',
    sliders: '<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>',
    wave: '<path d="M3 12h2M7 8v8M11 5v14M15 9v6M19 7v10M21 12h0"/>',
    bolt: '<path d="M13 3 5 13h6l-1 8 8-10h-6z"/>',
    search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>',
    folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
    back: '<path d="M15 18 9 12l6-6"/>',
    star: '<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>',
    starFill: '<path fill="currentColor" d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>',
    copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
    trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/>',
    play: '<path fill="currentColor" stroke="none" d="M8 5.5v13a1 1 0 0 0 1.5.9l10.4-6.5a1 1 0 0 0 0-1.8L9.5 4.6A1 1 0 0 0 8 5.5z"/>',
    pause: '<rect x="6" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none"/><rect x="14" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none"/>',
    volume: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11"/>',
    mute: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="m17 9 5 6M22 9l-5 6"/>',
    scissors: '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M8.1 8.1 20 20M8.1 15.9 20 4"/>',
    monitor: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
    monitors: '<rect x="2" y="5" width="12" height="9" rx="1.5"/><rect x="10" y="9" width="12" height="9" rx="1.5"/>',
    gamepad: '<path d="M7 8h10a4 4 0 0 1 4 4l.5 4a2.5 2.5 0 0 1-4.3 1.9L15 15.5H9l-2.2 2.4A2.5 2.5 0 0 1 2.5 16L3 12a4 4 0 0 1 4-4z"/><path d="M7 11v3M5.5 12.5h3"/><circle cx="16" cy="11.5" r=".8" fill="currentColor"/><circle cx="17.5" cy="13.5" r=".8" fill="currentColor"/>',
    refresh: '<path d="M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4"/>',
    rec: '<circle cx="12" cy="12" r="6" fill="currentColor" stroke="none"/>',
    stop: '<rect x="6.5" y="6.5" width="11" height="11" rx="2" fill="currentColor" stroke="none"/>',
    camera: '<path d="M4 8a2 2 0 0 1 2-2h2l1.5-2h5L16 6h2a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z"/><circle cx="12" cy="12.5" r="3.5"/>',
    stack: '<path d="m12 3 9 5-9 5-9-5z"/><path d="m3 13 9 5 9-5"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    check: '<path d="m5 12 5 5 9-10"/>',
    x: '<path d="M6 6l12 12M18 6 6 18"/>',
    image: '<rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="9" cy="10" r="2"/><path d="m21 16-5-5-9 9"/>',
  };
  const icon = (name) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${P[name] || ""}</svg>`;
  const paintIcons = (root = document) => $$("[data-icon]", root).forEach((el) => { el.innerHTML = icon(el.dataset.icon); });
  const setIcon = (el, name) => { const i = el.querySelector(".ico") || el; i.dataset.icon = name; i.innerHTML = icon(name); };

  // ---------- formatting ----------
  const fmtDur = (s) => { s = Math.max(0, Math.round(s || 0)); const h = Math.floor(s / 3600); const m = Math.floor((s % 3600) / 60); const r = String(s % 60).padStart(2, "0"); return h ? `${h}:${String(m).padStart(2, "0")}:${r}` : `${m}:${r}`; };
  const fmtTime = (s) => { const m = Math.floor(s / 60); const r = s - m * 60; return `${m}:${r.toFixed(1).padStart(4, "0")}`; };
  const fmtSize = (b) => {
    if (!b) return "0 MB";
    if (b >= 1024 ** 3) return `${(b / 1024 ** 3).toFixed(b >= 10 * 1024 ** 3 ? 0 : 1)} GB`;
    return `${Math.max(1, Math.round(b / 1024 ** 2))} MB`;
  };
  const fmtDate = (sec) => {
    const d = new Date(sec * 1000);
    const now = new Date();
    const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const time = d.toLocaleTimeString(state.lang, { hour: "2-digit", minute: "2-digit" });
    const diff = Math.round((day(now) - day(d)) / 86400000);
    if (diff === 0) return `${t("time.today")}, ${time}`;
    if (diff === 1) return `${t("time.yesterday")}, ${time}`;
    return `${d.toLocaleDateString(state.lang, { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" })}, ${time}`;
  };
  const dayLabel = (sec) => {
    const d = new Date(sec * 1000), now = new Date();
    const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const diff = Math.round((day(now) - day(d)) / 86400000);
    if (diff === 0) return t("time.today");
    if (diff === 1) return t("time.yesterday");
    return d.toLocaleDateString(state.lang, { weekday: "long", day: "numeric", month: "long", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
  };
  const fmtLen = (s) => s >= 60 ? `${Math.floor(s / 60)} min${s % 60 ? " " + (s % 60) + " s" : ""}` : `${s} s`;
  const fmtHours = (s) => { s = Math.round(s); const h = Math.floor(s / 3600); const m = Math.floor((s % 3600) / 60); return h ? `${h} h ${m} min` : m ? `${m} min` : `${s} s`; };
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const clipUrl = (name) => `https://clips.moments/${encodeURIComponent(name)}`;
  const codecName = (c) => ({ h264: "H.264", hevc: "HEVC", av1: "AV1", png: "PNG" }[c] || (c || "").toUpperCase());
  const isImage = (c) => c && c.kind === "image";
  const hevcPlayable = document.createElement("video").canPlayType('video/mp4; codecs="hvc1.1.6.L93.B0"') !== "";

  function toast(text) {
    const el = document.createElement("div");
    el.className = "toast";
    el.textContent = text;
    $("#toasts").append(el);
    setTimeout(() => { el.classList.add("out"); setTimeout(() => el.remove(), 300); }, 2600);
  }

  function dialog({ title, text = "", ok, input = null }) {
    return new Promise((resolve) => {
      $("#modalTitle").textContent = title;
      $("#modalText").textContent = text;
      $("#modalText").hidden = !text;
      $("#modalOk").textContent = ok;
      $("#modalCancel").textContent = t("action.cancel");
      const field = $("#modalInput");
      field.hidden = input === null;
      field.value = input ?? "";
      $("#modal").hidden = false;
      const done = (v) => { $("#modal").hidden = true; field.onkeydown = null; resolve(v); };
      $("#modalOk").onclick = () => done(input === null ? true : field.value.trim() || null);
      $("#modalCancel").onclick = () => done(input === null ? false : null);
      $("#modal").onclick = (e) => { if (e.target.id === "modal") done(input === null ? false : null); };
      field.onkeydown = (e) => { if (e.key === "Enter") $("#modalOk").click(); if (e.key === "Escape") $("#modalCancel").click(); };
      (input === null ? $("#modalOk") : field).focus();
      if (input !== null) field.select();
    });
  }
  const confirmBox = (title, text, ok) => dialog({ title, text, ok });

  // ---------- theme ----------
  const media = matchMedia("(prefers-color-scheme: dark)");
  function applyTheme() {
    const pref = state.settings?.theme || "system";
    document.documentElement.dataset.theme = pref === "system" ? (media.matches ? "dark" : "light") : pref;
  }
  media.addEventListener("change", applyTheme);

  // ---------- navigation ----------
  let page = "library";
  function show(name) {
    if (page === "viewer" && name !== "viewer") { const v = $("#video"); v.pause(); v.removeAttribute("src"); v.load(); state.current = null; $("#collectPop").hidden = true; }
    page = name;
    $$(".page").forEach((p) => p.classList.toggle("active", p.id === `page-${name}`));
    $$(".nav button").forEach((b) => b.classList.toggle("active", b.dataset.page === (name === "viewer" ? "library" : name)));
    if (name === "capture" || name === "games") loadWindows();
    if (name === "audio") loadDevices();
    if (name === "games") renderGames();
    $(".main").scrollTop = 0;
  }
  $$(".nav button").forEach((b) => b.addEventListener("click", () => show(b.dataset.page)));

  // ---------- status ----------
  function renderStatus() {
    const s = state.status || {};
    const dot = $("#statusDot");
    dot.className = "pulse";
    let title, sub = "";
    const res = s.height ? `${s.height}p${s.fps || state.settings?.fps || ""}` : "";
    const enc = codecName(s.codec) + (s.encoder ? ` · ${/nvenc/.test(s.encoder) ? "NVENC" : /amf/.test(s.encoder) ? "AMF" : /qsv/.test(s.encoder) ? "QSV" : "CPU"}` : "");
    if (s.ffmpegMissing) { title = t("status.noFfmpeg"); dot.classList.add("warn"); }
    else if (s.recording) { title = `${t("status.recording")} ${fmtDur(s.recordingSeconds)}`; dot.classList.add("rec"); sub = [res, enc].filter(Boolean).join(" · "); }
    else if (s.running && s.starting) { title = t("status.starting"); dot.classList.add("on"); }
    else if (s.running) { title = t("status.on"); dot.classList.add("on"); sub = [t("status.last", { n: fmtLen(s.bufferSeconds) }), res, enc].filter(Boolean).join(" · "); }
    else if (s.wantBuffer && s.error) {
      dot.classList.add("warn");
      const m = /^window-not-found:(.*)$/.exec(s.error);
      title = m ? t("status.windowMissing", { exe: m[1] }) : t("status.error");
      sub = m ? "" : s.error;
    } else if (s.wantBuffer) { title = t("status.starting"); dot.classList.add("on"); }
    else if (s.bufferMode === "games" && !s.game) { title = t("status.waitingGame"); }
    else { title = t("status.paused"); }
    $("#statusTitle").textContent = title;
    $("#statusSub").textContent = sub;
    $("#statusGame").hidden = !s.game;
    if (s.game) $("#statusGameName").textContent = s.game.name + (s.game.profile ? ` · ${t("status.profile")}` : "");
    const fill = s.running ? Math.min(100, (s.bufferedSeconds / Math.max(1, s.bufferSeconds)) * 100) : 0;
    $("#bufferFill").style.width = `${fill}%`;
    $("#saveClipBtn").disabled = !s.running || s.saving;
    $("#saveKbd").textContent = state.settings?.saveHotkey || "";
    $("#saveClipBtn").title = `${t("action.saveClip")}${state.settings?.saveHotkey ? ` (${state.settings.saveHotkey})` : ""}`;
    const bb = $("#bufferBtn");
    bb.innerHTML = `<span class="ico"></span><span>${t(s.wantBuffer ? "status.pause" : "status.resume")}</span>`;
    setIcon(bb, s.wantBuffer ? "pause" : "play");
    bb.disabled = !!s.ffmpegMissing;
    const rb = $("#recordBtn");
    rb.innerHTML = `<span class="ico"></span><span>${t(s.recording ? "status.stop" : "status.record")}</span>`;
    setIcon(rb, s.recording ? "stop" : "rec");
    rb.classList.toggle("active-state", !!s.recording);
    rb.disabled = !!s.ffmpegMissing;
    $("#shotBtn").disabled = !!s.ffmpegMissing;
    $("#shotBtn").title = `${t("action.screenshot")}${state.settings?.screenshotHotkey ? ` (${state.settings.screenshotHotkey})` : ""}`;
    $("#saveHotkeyErr").hidden = s.hotkeyOk?.save !== false;
    $("#recordHotkeyErr").hidden = s.hotkeyOk?.record !== false;
    $("#shotHotkeyErr").hidden = s.hotkeyOk?.shot !== false;
    const lv = s.levels || [0, 0];
    $("#levelGame").style.width = `${Math.min(100, Math.sqrt(lv[0]) * 100)}%`;
    $("#levelMic").style.width = `${Math.min(100, Math.sqrt(lv[1]) * 100)}%`;
    if (page === "games") renderGameNow();
  }
  $("#saveClipBtn").onclick = () => call("saveClip");
  $("#bufferBtn").onclick = async () => { state.status = await call("toggleBuffer"); renderStatus(); };
  $("#recordBtn").onclick = async () => { state.status = await call("toggleRecording"); renderStatus(); };
  $("#shotBtn").onclick = () => call("screenshot");

  // ---------- library ----------
  const collection = (name) => state.collections.find((c) => c.name === name);
  function matches(c, q) {
    if (!q) return true;
    const words = q.split(/\s+/).filter(Boolean);
    const hay = [c.title, c.game || "", ...(c.tags || []).map((x) => "#" + x)].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  }
  function filtered() {
    const q = state.query.trim().toLowerCase();
    const col = state.tab.startsWith("c:") ? collection(state.tab.slice(2)) : null;
    const rows = state.clips.filter((c) =>
      (state.tab !== "fav" || c.favorite) &&
      (state.tab !== "shots" || isImage(c)) &&
      (!col || col.clips.includes(c.name)) &&
      (!state.game || c.game === state.game) &&
      matches(c, q));
    const by = {
      new: (a, b) => b.created - a.created,
      old: (a, b) => a.created - b.created,
      long: (a, b) => b.duration - a.duration || b.created - a.created,
      short: (a, b) => a.duration - b.duration || b.created - a.created,
      big: (a, b) => b.size - a.size,
      game: (a, b) => (a.game || "~").localeCompare(b.game || "~", state.lang) || b.created - a.created,
    }[state.sort] || ((a, b) => b.created - a.created);
    return rows.sort(by);
  }
  let fresh = "";
  function card(c) {
    const tags = (c.tags || []).slice(0, 2).map((x) => `<span class="chip tag">#${esc(x)}</span>`).join("");
    return `
      <article class="clip${c.name === fresh ? " fresh" : ""}" tabindex="0" data-name="${esc(c.name)}">
        <div class="thumb" style="${c.thumb ? `background-image:url('https://thumbs.moments/${esc(c.thumb)}')` : ""}">
          <span class="play">${icon(isImage(c) ? "image" : "play")}</span>
          ${isImage(c) ? `<span class="badge">PNG</span>` : `<span class="dur">${fmtDur(c.duration)}</span>`}
          ${!isImage(c) && c.codec && c.codec !== "h264" ? `<span class="badge">${codecName(c.codec)}</span>` : ""}
          ${c.game && state.sort !== "game" ? `<span class="gamechip">${esc(c.game)}</span>` : ""}
          <i class="progress"></i>
        </div>
        <button class="star${c.favorite ? " on" : ""}" title="${esc(t("action.favourite"))}"><span class="ico">${icon(c.favorite ? "starFill" : "star")}</span></button>
        <div class="clip-body">
          <div class="clip-title" title="${esc(c.title)}">${esc(c.title)}</div>
          <div class="clip-meta">${tags}<span>${fmtDate(c.created)}</span><span>· ${fmtSize(c.size)}</span></div>
        </div>
      </article>`;
  }
  function renderTabs() {
    const n = (f) => state.clips.filter(f).length;
    const tabs = [
      ["all", t("library.all"), state.clips.length],
      ["fav", t("library.favourites"), n((c) => c.favorite)],
      ["shots", t("library.shots"), n(isImage)],
      ...state.collections.map((c) => [`c:${c.name}`, c.name, c.clips.length]),
    ];
    if (!tabs.some(([k]) => k === state.tab)) state.tab = "all";
    $("#libraryTabs").innerHTML = tabs.map(([k, label, count]) => `<button data-tab="${esc(k)}" class="${k === state.tab ? "on" : ""}">${k.startsWith("c:") ? `<span class="ico">${icon("stack")}</span>` : ""}${esc(label)}<em>${count}</em></button>`).join("")
      + `<button class="add-tab" id="addCollection" title="${esc(t("collection.newTitle"))}"><span class="ico">${icon("plus")}</span>${esc(t("library.newCollection"))}</button>`;
    const col = state.tab.startsWith("c:") ? collection(state.tab.slice(2)) : null;
    $("#collectionBar").hidden = !col;
    if (col) $("#collectionInfo").textContent = t("collection.info", { n: col.clips.length });
  }
  function renderLibrary() {
    const total = state.clips.reduce((a, c) => a + (c.size || 0), 0);
    $("#librarySummary").textContent = state.clips.length === 1 ? t("library.summary1", { size: fmtSize(total) }) : t("library.summary", { n: state.clips.length, size: fmtSize(total) });
    $("#clipCount").textContent = state.clips.length || "";
    const games = [...new Set(state.clips.map((c) => c.game).filter(Boolean))].sort((a, b) => a.localeCompare(b, state.lang));
    const gf = $("#gameFilter");
    if (state.game && !games.includes(state.game)) state.game = "";
    gf.innerHTML = `<option value="">${esc(t("library.allGames"))}</option>` + games.map((g) => `<option ${g === state.game ? "selected" : ""}>${esc(g)}</option>`).join("");
    gf.hidden = games.length < 2;
    $("#sortSelect").value = state.sort;
    renderTabs();
    const rows = filtered();
    $("#empty").hidden = rows.length > 0;
    $("#emptyText").innerHTML = !state.clips.length
      ? esc(t("library.empty", { key: "\u0000", n: fmtLen(state.settings?.bufferSeconds || 60) })).replace("\u0000", `<kbd>${esc(state.settings?.saveHotkey || "")}</kbd>`)
      : state.tab.startsWith("c:") && !state.query && !state.game ? esc(t("library.emptyCollection")) : esc(t("library.emptyFiltered"));
    let html = "";
    if (state.sort === "game") {
      let last = null;
      for (const c of rows) {
        const g = c.game || "—";
        if (g !== last) {
          const group = rows.filter((x) => (x.game || "—") === g);
          html += `<div class="group-head">${esc(g)}<span>${group.length} · ${fmtSize(group.reduce((a, x) => a + x.size, 0))}</span></div>`;
          last = g;
        }
        html += card(c);
      }
    } else if (state.sort === "new" || state.sort === "old") {
      let last = null;
      for (const c of rows) {
        const day = dayLabel(c.created);
        if (day !== last) {
          const n = rows.filter((x) => dayLabel(x.created) === day).length;
          html += `<div class="group-head">${esc(day)}<span>${n}</span></div>`;
          last = day;
        }
        html += card(c);
      }
    } else html = rows.map(card).join("");
    stopPreview();
    $("#grid").innerHTML = html;
    fresh = "";
  }
  $("#grid").addEventListener("click", async (e) => {
    const el = e.target.closest(".clip");
    if (!el) return;
    const clip = state.clips.find((c) => c.name === el.dataset.name);
    if (!clip) return;
    if (e.target.closest(".star")) {
      clip.favorite = !clip.favorite;
      await call("favorite", { name: clip.name, value: clip.favorite });
      renderLibrary();
      return;
    }
    openClip(clip);
  });
  $("#grid").addEventListener("keydown", (e) => { if (e.key === "Enter") e.target.closest(".clip")?.click(); });
  $("#search").addEventListener("input", (e) => { state.query = e.target.value; if (page !== "library") show("library"); renderLibrary(); });
  $("#gameFilter").addEventListener("change", (e) => { state.game = e.target.value; renderLibrary(); });
  $("#sortSelect").addEventListener("change", (e) => { state.sort = e.target.value; localStorage.setItem("sort", state.sort); renderLibrary(); });
  $("#libraryTabs").addEventListener("click", async (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    if (b.id === "addCollection") return newCollection();
    state.tab = b.dataset.tab;
    renderLibrary();
  });
  async function newCollection(addClip) {
    const name = await dialog({ title: t("collection.newTitle"), text: t("collection.newText"), ok: t("games.add"), input: "" });
    if (!name) return null;
    const r = await call("collection", { action: "create", collection: name });
    if (!r.ok) { toast(t("collection.exists")); return null; }
    state.collections = r.collections;
    if (addClip) state.collections = (await call("collection", { action: "add", collection: name, clip: addClip })).collections;
    else state.tab = `c:${name}`;
    renderLibrary();
    return name;
  }
  $("#renameCollection").onclick = async () => {
    const old = state.tab.slice(2);
    const name = await dialog({ title: t("collection.renameTitle"), ok: t("collection.rename"), input: old });
    if (!name || name === old) return;
    const r = await call("collection", { action: "rename", collection: old, to: name });
    if (!r.ok) return toast(t("collection.exists"));
    state.collections = r.collections; state.tab = `c:${name}`; renderLibrary();
  };
  $("#deleteCollection").onclick = async () => {
    const name = state.tab.slice(2);
    if (!(await confirmBox(t("collection.deleteTitle"), t("collection.deleteText", { name }), t("action.delete2")))) return;
    state.collections = (await call("collection", { action: "delete", collection: name })).collections;
    state.tab = "all"; renderLibrary();
  };
  $("#openFolderBtn").onclick = () => call("openFolder");
  $("#openFolder2").onclick = () => call("openFolder");

  // hover preview: a muted video plays inside the thumbnail after a short delay
  let preview = { el: null, timer: 0, video: null };
  function stopPreview() {
    clearTimeout(preview.timer);
    if (preview.video) { preview.video.pause(); preview.video.removeAttribute("src"); preview.video.load(); preview.video.remove(); }
    preview.el?.classList.remove("previewing");
    preview = { el: null, timer: 0, video: null };
  }
  $("#grid").addEventListener("mouseover", (e) => {
    const el = e.target.closest(".clip");
    if (!el || el === preview.el) return;
    stopPreview();
    const clip = state.clips.find((c) => c.name === el.dataset.name);
    if (!clip || isImage(clip) || (clip.codec === "hevc" && !hevcPlayable)) return;
    preview.el = el;
    preview.timer = setTimeout(() => {
      const v = document.createElement("video");
      v.muted = true; v.loop = true; v.playsInline = true; v.preload = "auto";
      v.src = clipUrl(clip.name);
      const bar = el.querySelector(".progress");
      v.addEventListener("loadedmetadata", () => { if (v.duration > 8) v.currentTime = Math.min(v.duration * 0.25, v.duration - 6); });
      v.addEventListener("playing", () => { v.classList.add("on"); el.classList.add("previewing"); });
      v.addEventListener("timeupdate", () => { if (bar && v.duration) bar.style.width = `${(v.currentTime / v.duration) * 100}%`; });
      el.querySelector(".thumb").prepend(v);
      preview.video = v;
      v.play().catch(() => {});
    }, 350);
  });
  $("#grid").addEventListener("mouseleave", stopPreview);
  $("#grid").addEventListener("mouseout", (e) => { if (preview.el && !preview.el.contains(e.relatedTarget)) { const bar = preview.el.querySelector(".progress"); if (bar) bar.style.width = "0"; stopPreview(); } });

  // ---------- viewer ----------
  const video = $("#video");
  const trim = { start: 0, end: 0, dur: 0 };
  function openClip(clip) {
    stopPreview();
    state.current = clip;
    show("viewer");
    $("#clipTitle").value = clip.title;
    const image = isImage(clip);
    $("#trimCard").hidden = image;
    video.hidden = image;
    $("#bigPlay").hidden = image;
    $("#still").hidden = !image;
    const note = !image && clip.codec === "hevc" && !hevcPlayable;
    $("#playerNote").hidden = !note;
    $("#playerNote").textContent = note ? t("viewer.hevcNoPreview") : "";
    if (image) { video.removeAttribute("src"); video.load(); $("#still").src = clipUrl(clip.name); }
    else { $("#still").removeAttribute("src"); video.src = clipUrl(clip.name); video.muted = false; }
    $("#mixGame").value = 100; $("#mixMic").value = 100; renderMix();
    trim.start = 0; trim.end = clip.duration || 0; trim.dur = clip.duration || 0;
    renderClipMeta();
    renderTrim();
  }
  function renderClipMeta() {
    const c = state.current;
    if (!c) return;
    const res = c.height ? `${c.width}×${c.height}` : "";
    $("#clipMeta").textContent = [c.game, fmtDate(c.created), isImage(c) ? "" : fmtDur(c.duration), res, fmtSize(c.size)].filter(Boolean).join(" · ");
    $("#favBtn").classList.toggle("on", !!c.favorite);
    setIcon($("#favBtn"), c.favorite ? "starFill" : "star");
    $("#collectBtn").classList.toggle("on", state.collections.some((x) => x.clips.includes(c.name)));
    $("#mixCard").hidden = isImage(c) || (c.tracks || 0) < 3;
    const facts = [
      [t("info.game"), c.game || "—"],
      [t("info.created"), fmtDate(c.created)],
      ...(isImage(c) ? [] : [[t("info.length"), fmtDur(c.duration)]]),
      [t("info.resolution"), res || "—"],
      [t("info.codec"), codecName(c.codec) || "—"],
      ...(isImage(c) ? [] : [[t("info.audio"), !c.tracks ? t("info.none") : c.tracks >= 3 ? t("info.tracksN", { n: c.tracks }) : t("info.tracks1")]]),
      [t("info.size"), fmtSize(c.size)],
    ];
    $("#facts").innerHTML = facts.map(([k, v]) => `<dt>${esc(k)}</dt><dd title="${esc(v)}">${esc(v)}</dd>`).join("");
    renderTags();
  }
  video.addEventListener("loadedmetadata", () => {
    if (isFinite(video.duration) && video.duration > 0) {
      trim.dur = video.duration;
      if (!trim.end || trim.end > trim.dur) trim.end = trim.dur;
      renderTrim();
    }
  });
  const pct = (s) => (trim.dur ? (s / trim.dur) * 100 : 0);
  function renderTrim() {
    $("#hStart").style.left = `${pct(trim.start)}%`;
    $("#hEnd").style.left = `${pct(trim.end)}%`;
    $("#sel").style.left = `${pct(trim.start)}%`;
    $("#sel").style.width = `${pct(trim.end - trim.start)}%`;
    $("#playhead").style.left = `${pct(video.currentTime || 0)}%`;
    $("#timeNow").textContent = fmtDur(video.currentTime);
    $("#timeTotal").textContent = fmtDur(trim.dur);
    $("#trimInfo").textContent = `${fmtTime(trim.start)} – ${fmtTime(trim.end)} · ${t("trim.selection", { len: fmtTime(trim.end - trim.start) })}`;
    const changed = trim.start > 0.05 || trim.end < trim.dur - 0.05;
    $("#trimSave").disabled = !changed;
    $("#trimReplace").disabled = !changed;
    $("#trimReset").disabled = !changed;
  }
  video.addEventListener("timeupdate", () => {
    if (!video.paused && trim.end && video.currentTime >= trim.end) { video.pause(); video.currentTime = trim.end; }
    renderTrim();
  });
  const syncPlay = () => {
    setIcon($("#playBtn"), video.paused ? "play" : "pause");
    $("#bigPlay").classList.toggle("hide", !video.paused);
  };
  video.addEventListener("play", syncPlay);
  video.addEventListener("pause", syncPlay);
  function togglePlay() {
    if (isImage(state.current)) return;
    if (video.paused) {
      if (video.currentTime < trim.start || video.currentTime >= trim.end - 0.05) video.currentTime = trim.start;
      video.play();
    } else video.pause();
  }
  $("#playBtn").onclick = togglePlay;
  $("#bigPlay").onclick = togglePlay;
  video.onclick = togglePlay;
  $("#muteBtn").onclick = () => { video.muted = !video.muted; setIcon($("#muteBtn"), video.muted ? "mute" : "volume"); };
  const timeline = $("#timeline");
  const posToTime = (x) => { const r = timeline.getBoundingClientRect(); return Math.min(1, Math.max(0, (x - r.left) / r.width)) * trim.dur; };
  function drag(kind, e) {
    e.preventDefault();
    const move = (ev) => {
      const tm = posToTime(ev.clientX);
      if (kind === "start") trim.start = Math.min(tm, trim.end - 0.5);
      else if (kind === "end") trim.end = Math.max(tm, trim.start + 0.5);
      else video.currentTime = tm;
      trim.start = Math.max(0, trim.start); trim.end = Math.min(trim.dur, trim.end);
      if (kind !== "seek") video.currentTime = kind === "start" ? trim.start : trim.end;
      renderTrim();
    };
    move(e);
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }
  $("#hStart").addEventListener("pointerdown", (e) => { e.stopPropagation(); drag("start", e); });
  $("#hEnd").addEventListener("pointerdown", (e) => { e.stopPropagation(); drag("end", e); });
  timeline.addEventListener("pointerdown", (e) => drag("seek", e));
  $("#trimReset").onclick = () => { trim.start = 0; trim.end = trim.dur; renderTrim(); };

  async function exportClip(args, replace, buttons) {
    const c = state.current;
    if (!c) return;
    if (replace && !(await confirmBox(t("confirm.replaceTitle"), t("confirm.replaceText"), t("trim.replace")))) return;
    video.pause();
    if (replace) { video.removeAttribute("src"); video.load(); }
    buttons.forEach((b) => { b.disabled = true; });
    toast(t("trim.working"));
    const r = await call("export", { name: c.name, replace, ...args });
    buttons.forEach((b) => { b.disabled = false; });
    if (r.ok) {
      state.clips = r.clips;
      renderLibrary();
      toast(t("trim.done"));
      const clip = state.clips.find((x) => x.name === r.name);
      if (clip) openClip(clip);
    } else {
      toast(`${t("trim.failed")}: ${r.error || ""}`);
      if (replace) video.src = clipUrl(c.name);
      renderTrim(); renderMix();
    }
  }
  const trimButtons = () => [$("#trimSave"), $("#trimReplace")];
  $("#trimSave").onclick = () => exportClip({ start: trim.start, end: trim.end }, false, trimButtons());
  $("#trimReplace").onclick = () => exportClip({ start: trim.start, end: trim.end }, true, trimButtons());

  // audio mix (separate game / mic tracks)
  function renderMix() {
    $("#mixGameOut").textContent = `${$("#mixGame").value} %`;
    $("#mixMicOut").textContent = `${$("#mixMic").value} %`;
    const changed = $("#mixGame").value !== "100" || $("#mixMic").value !== "100";
    $("#mixSave").disabled = $("#mixReplace").disabled = !changed;
  }
  $("#mixGame").addEventListener("input", renderMix);
  $("#mixMic").addEventListener("input", renderMix);
  const mixArgs = () => {
    const a = { game: Number($("#mixGame").value) / 100, mic: Number($("#mixMic").value) / 100 };
    const cut = trim.start > 0.05 || trim.end < trim.dur - 0.05;
    return cut ? { ...a, start: trim.start, end: trim.end } : a;
  };
  $("#mixSave").onclick = () => exportClip(mixArgs(), false, [$("#mixSave"), $("#mixReplace")]);
  $("#mixReplace").onclick = () => exportClip(mixArgs(), true, [$("#mixSave"), $("#mixReplace")]);

  // tags
  function renderTags() {
    const c = state.current;
    const box = $("#tagBox");
    $$(".chip", box).forEach((x) => x.remove());
    (c?.tags || []).forEach((tag) => {
      const chip = document.createElement("span");
      chip.className = "chip";
      chip.innerHTML = `#${esc(tag)}<button title="×">${icon("x")}</button>`;
      chip.querySelector("button").onclick = () => setTags(c.tags.filter((x) => x !== tag));
      box.insertBefore(chip, $("#tagInput"));
    });
  }
  async function setTags(tags) {
    const c = state.current;
    if (!c) return;
    const r = await call("tags", { name: c.name, tags });
    if (r.ok) { c.tags = r.tags; const row = state.clips.find((x) => x.name === c.name); if (row) row.tags = r.tags; renderTags(); renderLibrary(); }
  }
  $("#tagInput").addEventListener("keydown", (e) => {
    const v = e.target.value.trim().replace(/^#/, "");
    if ((e.key === "Enter" || e.key === ",") && v) { e.preventDefault(); e.target.value = ""; setTags([...(state.current?.tags || []), v]); }
    else if (e.key === "Backspace" && !e.target.value && state.current?.tags?.length) setTags(state.current.tags.slice(0, -1));
  });
  $("#tagBox").addEventListener("click", (e) => { if (e.target.id === "tagBox") $("#tagInput").focus(); });

  // collections popover
  function renderCollectPop() {
    const c = state.current;
    const pop = $("#collectPop");
    pop.innerHTML = (state.collections.length
      ? state.collections.map((col) => `<button data-col="${esc(col.name)}"><span class="check${col.clips.includes(c.name) ? " on" : ""}">${icon("check")}</span>${esc(col.name)}</button>`).join("")
      : `<div class="empty-pop">${esc(t("collection.none"))}</div>`)
      + `<div class="sep"></div><button data-new="1"><span class="ico">${icon("plus")}</span>${esc(t("collection.new"))}</button>`;
  }
  $("#collectBtn").onclick = (e) => { e.stopPropagation(); const pop = $("#collectPop"); pop.hidden = !pop.hidden; if (!pop.hidden) renderCollectPop(); };
  $("#collectPop").addEventListener("click", async (e) => {
    e.stopPropagation();
    const b = e.target.closest("button");
    const c = state.current;
    if (!b || !c) return;
    if (b.dataset.new) { $("#collectPop").hidden = true; await newCollection(c.name); renderClipMeta(); return; }
    const col = collection(b.dataset.col);
    const add = !col.clips.includes(c.name);
    state.collections = (await call("collection", { action: add ? "add" : "remove", collection: col.name, clip: c.name })).collections;
    renderCollectPop(); renderClipMeta(); renderTabs();
  });
  addEventListener("click", () => { $("#collectPop").hidden = true; });

  $("#backBtn").onclick = () => show("library");
  async function rename() {
    const c = state.current;
    const title = $("#clipTitle").value.trim();
    if (!c || !title || title === c.title) { $("#clipTitle").value = c?.title || ""; return; }
    const image = isImage(c);
    const playing = !video.paused;
    const at = video.currentTime;
    if (!image) { video.pause(); video.removeAttribute("src"); video.load(); }
    const r = await call("rename", { name: c.name, title });
    if (r.ok) {
      state.clips = r.clips;
      state.current = state.clips.find((x) => x.name === r.name) || c;
      state.collections = (await call("info")).collections || state.collections;
      toast(t("toast.renamed")); renderLibrary();
    }
    const cur = state.current;
    $("#clipTitle").value = cur.title;
    if (image) $("#still").src = clipUrl(cur.name);
    else { video.src = clipUrl(cur.name); video.currentTime = at; if (playing) video.play(); }
    renderClipMeta();
  }
  $("#clipTitle").addEventListener("keydown", (e) => { if (e.key === "Enter") e.target.blur(); if (e.key === "Escape") { e.target.value = state.current?.title || ""; e.target.blur(); } });
  $("#clipTitle").addEventListener("blur", rename);
  $("#favBtn").onclick = async () => {
    const c = state.current; if (!c) return;
    c.favorite = !c.favorite;
    await call("favorite", { name: c.name, value: c.favorite });
    renderClipMeta(); renderLibrary();
  };
  $("#copyBtn").onclick = async () => { const c = state.current; if (c && (await call("copy", { name: c.name })).ok) toast(t("toast.copied")); };
  $("#revealBtn").onclick = () => state.current && call("reveal", { name: state.current.name });
  $("#deleteBtn").onclick = async () => {
    const c = state.current; if (!c) return;
    if (!(await confirmBox(t("confirm.deleteTitle"), t("confirm.deleteText", { name: c.title }), t("action.delete2")))) return;
    video.pause(); video.removeAttribute("src"); video.load();
    const r = await call("delete", { name: c.name });
    if (r.ok) { state.clips = r.clips; state.collections = r.collections; toast(t("toast.deleted")); show("library"); renderLibrary(); }
  };
  addEventListener("keydown", (e) => {
    if (page !== "viewer" || e.target.matches("input, select") || !$("#modal").hidden || isImage(state.current)) return;
    if (e.code === "Space") { e.preventDefault(); togglePlay(); }
    else if (e.key === "i" || e.key === "I") { trim.start = Math.min(video.currentTime, trim.end - 0.5); renderTrim(); }
    else if (e.key === "o" || e.key === "O") { trim.end = Math.max(video.currentTime, trim.start + 0.5); renderTrim(); }
    else if (e.key === "ArrowLeft") video.currentTime = Math.max(0, video.currentTime - 2);
    else if (e.key === "ArrowRight") video.currentTime = Math.min(trim.dur, video.currentTime + 2);
    else if (e.key === "Escape") show("library");
  });

  // ---------- games: stats + profiles ----------
  function renderGames() {
    const vids = state.clips.filter((c) => !isImage(c));
    const size = state.clips.reduce((a, c) => a + (c.size || 0), 0);
    const length = vids.reduce((a, c) => a + (c.duration || 0), 0);
    const groups = new Map();
    for (const c of state.clips) {
      const g = c.game || "—";
      const x = groups.get(g) || { name: g, clips: 0, shots: 0, size: 0, length: 0 };
      if (isImage(c)) x.shots++; else x.clips++;
      x.size += c.size || 0; x.length += c.duration || 0;
      groups.set(g, x);
    }
    const rows = [...groups.values()].sort((a, b) => b.size - a.size);
    $("#statGrid").innerHTML = [
      [t("games.clips"), vids.length], [t("games.size"), fmtSize(size)], [t("games.length"), fmtHours(length)], [t("games.games"), rows.filter((r) => r.name !== "—").length],
    ].map(([k, v]) => `<div><span>${esc(k)}</span><b>${esc(v)}</b></div>`).join("");
    const max = Math.max(1, ...rows.map((r) => r.size));
    $("#gameStats").innerHTML = rows.length
      ? `<div class="game-row head"><span>${esc(t("games.colGame"))}</span><span>${esc(t("games.colShare"))}</span><span class="num">${esc(t("games.colClips"))}</span><span class="num">${esc(t("games.colLength"))}</span><span class="num">${esc(t("games.colSize"))}</span></div>`
        + rows.map((r) => `<div class="game-row link" data-game="${esc(r.name)}"><span class="name" title="${esc(r.name)}">${esc(r.name)}</span><span class="bar"><i style="width:${(r.size / max) * 100}%"></i></span><span class="num">${r.clips}${r.shots ? ` + ${r.shots}` : ""}</span><span class="num">${fmtDur(r.length)}</span><span class="num">${fmtSize(r.size)}</span></div>`).join("")
      : `<div class="empty-row">${esc(t("games.noStats"))}</div>`;
    renderGameNow();
    renderProfiles();
  }
  $("#gameStats").addEventListener("click", (e) => {
    const row = e.target.closest(".game-row.link");
    if (!row || row.dataset.game === "—") return;
    state.game = row.dataset.game; state.tab = "all";
    show("library"); renderLibrary();
  });
  function renderGameNow() {
    const g = state.status.game;
    $("#gameNow").textContent = g ? t("games.nowGame", { name: g.name, exe: g.exe }) : t("games.nowNone");
    $("#profileFromGame").disabled = !g || !!profileFor(g.exe);
  }
  const profileFor = (exe) => (state.settings?.profiles || []).find((p) => p.exe.toLowerCase() === exe.toLowerCase());
  function opt(value, label, current) { return `<option value="${esc(value)}"${String(current) === String(value) ? " selected" : ""}>${esc(label)}</option>`; }
  function renderProfiles() {
    const s = state.settings;
    if (!s) return;
    const live = state.status.game?.exe?.toLowerCase();
    const mons = state.info.monitors || [];
    $("#profiles").innerHTML = (s.profiles || []).map((p, i) => {
      const buf = [15, 30, 45, 60, 90, 120, 180, 300];
      const src = p.source || "default";
      return `<div class="settings-card profile" data-i="${i}">
        <div class="profile-head">
          <span class="emblem"><span class="ico">${icon("gamepad")}</span></span>
          <input data-f="name" value="${esc(p.name || "")}" placeholder="${esc(t("games.namePh"))}" maxlength="80">
          <span class="exe mono">${esc(p.exe)}</span>
          ${live === p.exe.toLowerCase() ? `<span class="live">● ${esc(t("games.active"))}</span>` : ""}
          <button class="button secondary square danger" data-remove="${i}" title="${esc(t("games.remove"))}"><span class="ico">${icon("trash")}</span></button>
        </div>
        <div class="profile-body">
          <label>${esc(t("games.pBuffer"))}<select data-f="bufferSeconds">${opt("", t("games.default"), p.bufferSeconds ?? "")}${buf.map((b) => opt(b, fmtLen(b), p.bufferSeconds)).join("")}</select></label>
          <label>${esc(t("games.pFps"))}<select data-f="fps">${opt("", t("games.default"), p.fps ?? "")}${[30, 60, 120, 144].map((f) => opt(f, f, p.fps)).join("")}</select></label>
          <label>${esc(t("games.pRes"))}<select data-f="resolution">${opt("", t("games.default"), p.resolution ?? "")}${opt(0, t("capture.native"), p.resolution)}${[2160, 1440, 1080, 720].map((r) => opt(r, r + "p", p.resolution)).join("")}</select></label>
          <label>${esc(t("games.pSource"))}<select data-f="source">${opt("default", t("games.default"), src)}${opt("window", t("games.srcWindow"), src)}${opt("screen", t("games.srcScreen"), src)}${mons.map((m) => opt(`monitor:${m.index}`, t("games.srcMonitor", { n: m.index + 1 }), src)).join("")}</select></label>
        </div>
      </div>`;
    }).join("");
    const taken = new Set((s.profiles || []).map((p) => p.exe.toLowerCase()));
    const wins = state.windows.filter((w) => !taken.has(w.exe.toLowerCase()));
    $("#profileWindow").innerHTML = wins.length ? wins.map((w) => `<option value="${esc(w.exe)}" data-title="${esc(w.title)}">${esc(w.title.length > 40 ? w.title.slice(0, 39) + "…" : w.title)} (${esc(w.exe)})</option>`).join("") : `<option value="">—</option>`;
    $("#addProfile").disabled = !wins.length;
  }
  $("#profiles").addEventListener("change", (e) => {
    const card = e.target.closest(".profile");
    const f = e.target.dataset.f;
    if (!card || !f) return;
    const p = state.settings.profiles[Number(card.dataset.i)];
    const v = e.target.value;
    if (f === "name" || f === "source") p[f] = v;
    else p[f] = v === "" ? null : Number(v);
    saveSettings();
  });
  $("#profiles").addEventListener("click", (e) => {
    const b = e.target.closest("[data-remove]");
    if (!b) return;
    state.settings.profiles.splice(Number(b.dataset.remove), 1);
    renderProfiles(); saveSettings();
  });
  function addProfile(exe, name) {
    if (!exe || profileFor(exe)) return;
    state.settings.profiles = [...(state.settings.profiles || []), { exe, name: name || "", bufferSeconds: null, fps: null, resolution: null, source: "default" }];
    renderProfiles(); renderGameNow(); saveSettings();
  }
  $("#addProfile").onclick = () => { const o = $("#profileWindow").selectedOptions[0]; if (o?.value) addProfile(o.value, ""); };
  $("#profileFromGame").onclick = () => { const g = state.status.game; if (g) addProfile(g.exe, g.name); };
  $("#refreshWindows2").onclick = () => loadWindows();

  // ---------- settings ----------
  let saveTimer = 0;
  let edits = 0;
  function saveSettings() {
    clearTimeout(saveTimer);
    edits++;
    saveTimer = setTimeout(async () => {
      const sent = edits;
      const r = await call("saveSettings", { settings: state.settings });
      if (r.ok) {
        const langChanged = r.info.lang !== state.lang;
        // a newer local edit is already on its way: don't let this reply roll it back
        if (sent === edits) state.settings = r.settings;
        state.status = r.status; state.info = r.info; state.lang = r.info.lang;
        state.collections = r.info.collections || state.collections;
        applyTheme();
        if (langChanged) translate();
        renderSettings(); renderStatus(); renderLibrary();
        if (page === "games" && !document.activeElement?.closest(".profile")) renderProfiles();
      }
    }, 250);
  }
  const setKey = (k, v) => { state.settings[k] = v; renderSettings(); saveSettings(); };

  $$("[data-k]").forEach((el) => {
    const k = el.dataset.k;
    const num = el.hasAttribute("data-num");
    if (el.classList.contains("seg") || el.classList.contains("theme-options")) {
      el.addEventListener("click", (e) => { const b = e.target.closest("button"); if (b && !b.disabled) setKey(k, num ? Number(b.dataset.v) : b.dataset.v); });
    } else if (el.classList.contains("switch")) {
      el.addEventListener("click", () => setKey(k, !state.settings[k]));
    } else if (el.type === "range") {
      el.addEventListener("input", () => { state.settings[k] = Number(el.value); el.nextElementSibling.textContent = `${el.value} %`; });
      el.addEventListener("change", () => setKey(k, Number(el.value)));
    } else {
      el.addEventListener("change", () => setKey(k, num ? Number(el.value) : el.value));
    }
  });
  $("#bitrate").addEventListener("input", (e) => { $("#bitrateOut").textContent = `${e.target.value} Mb/s`; });
  $("#bitrate").addEventListener("change", (e) => setKey("bitrateKbps", Number(e.target.value) * 1000));
  const offsetLabel = (v) => `${v > 0 ? "+" : ""}${v} ms`;
  $("#offset").addEventListener("input", (e) => { $("#offsetOut").textContent = offsetLabel(Number(e.target.value)); });
  $("#offset").addEventListener("change", (e) => setKey("audioOffsetMs", Number(e.target.value)));

  $$("#targetSeg button").forEach((b) => b.addEventListener("click", () => {
    const v = b.dataset.v;
    if (v === "screen") setKey("target", { kind: "screen" });
    else if (v === "monitor") setKey("target", { kind: "monitor", index: Number($("#monitorSelect").value || 0) });
    else {
      const exe = $("#windowSelect").value;
      if (exe) setKey("target", { kind: "window", exe });
      else { state.settings.target = { kind: "window", exe: "" }; renderSettings(); }
    }
  }));
  $("#monitorSelect").addEventListener("change", (e) => setKey("target", { kind: "monitor", index: Number(e.target.value) }));
  $("#windowSelect").addEventListener("change", (e) => { if (e.target.value) setKey("target", { kind: "window", exe: e.target.value }); });
  $("#refreshWindows").onclick = () => loadWindows();
  $("#changeFolder").onclick = async () => { const r = await call("pickFolder"); if (r.path) setKey("saveFolder", r.path); };

  async function loadWindows() { state.windows = await call("windows"); renderSettings(); if (page === "games") renderProfiles(); }
  async function loadDevices() { const r = await call("audioDevices"); state.mics = r.inputs; state.outputs = r.outputs; renderSettings(); }

  function estimateKbps() {
    const s = state.settings;
    if (s.quality === "custom") return s.bitrateKbps;
    const base = { low: 8000, medium: 14000, high: 24000 }[s.quality] || 24000;
    const h = s.resolution || state.status.height || 1080;
    const eff = { h264: 1, hevc: 0.7, av1: 0.6 }[s.codec] || 1;
    return Math.round((base * (Math.max(360, h) / 1080) ** 2 * Math.sqrt(s.fps / 60) * eff) / 500) * 500;
  }

  function renderSettings() {
    const s = state.settings;
    if (!s) return;
    $$("[data-k]").forEach((el) => {
      const v = s[el.dataset.k];
      if (el.classList.contains("seg") || el.classList.contains("theme-options")) $$("button", el).forEach((b) => b.classList.toggle("on", String(v) === b.dataset.v));
      else if (el.classList.contains("switch")) el.setAttribute("aria-checked", String(!!v));
      else if (el.type === "range") { el.value = v; el.nextElementSibling.textContent = `${v} %`; }
      else if (el.id !== "micSelect" && el.id !== "outputSelect") el.value = String(v);
    });
    $$("[data-show]").forEach((el) => { el.hidden = !s[el.dataset.show]; });
    // source
    const kind = s.target?.kind || "screen";
    $$("#targetSeg button").forEach((b) => b.classList.toggle("on", b.dataset.v === kind));
    $("#monitorField").hidden = kind !== "monitor";
    $("#windowField").hidden = kind !== "window";
    const mons = state.info.monitors || [];
    $("#monitorSelect").innerHTML = mons.map((m) => `<option value="${m.index}">${m.index + 1}. ${esc(m.name.replace("\\\\.\\", ""))} — ${m.width}×${m.height}${m.primary ? " ★" : ""}</option>`).join("");
    if (kind === "monitor") $("#monitorSelect").value = String(s.target.index);
    const wins = [...state.windows];
    if (kind === "window" && s.target.exe && !wins.some((w) => w.exe.toLowerCase() === s.target.exe.toLowerCase())) wins.unshift({ exe: s.target.exe, title: s.target.exe });
    $("#windowSelect").innerHTML = `<option value="">—</option>` + wins.map((w) => `<option value="${esc(w.exe)}">${esc(w.title.length > 46 ? w.title.slice(0, 45) + "…" : w.title)} (${esc(w.exe)})</option>`).join("");
    if (kind === "window") $("#windowSelect").value = s.target.exe || "";
    // audio devices
    const devSelect = (sel, list, current, label) => {
      const rows = [...list];
      if (current && !rows.some((d) => d.id === current)) rows.push({ id: current, name: current });
      sel.innerHTML = `<option value="">${esc(label)}</option>` + rows.map((d) => `<option value="${esc(d.id)}">${esc(d.name)}</option>`).join("");
      sel.value = current || "";
    };
    devSelect($("#micSelect"), state.mics, s.microphoneDevice, t("capture.defaultDevice"));
    devSelect($("#outputSelect"), state.outputs, s.systemDevice, t("audio.defaultOutput"));
    $("#offset").value = s.audioOffsetMs || 0;
    $("#offsetOut").textContent = offsetLabel(s.audioOffsetMs || 0);
    // bitrate
    const kbps = estimateKbps();
    $("#bitrateField").hidden = s.quality !== "custom";
    $("#bitrate").value = Math.round(s.bitrateKbps / 1000);
    $("#bitrateOut").textContent = `${Math.round(s.bitrateKbps / 1000)} Mb/s`;
    $("#bitrateHint").textContent = t("capture.bitrateHint", { rate: (kbps / 1000).toFixed(kbps % 1000 ? 1 : 0), mb: Math.round(((kbps + 192) * 60) / 8 / 1024) });
    // codec + encoders
    const encs = state.info.encoders || {};
    const detected = Object.keys(encs).length > 0;
    const forCodec = encs[s.codec] || [];
    $$("#codecSeg button").forEach((b) => { b.disabled = detected && !(encs[b.dataset.v] || []).length; });
    const codecText = { h264: "capture.codecH264", hevc: "capture.codecHevc", av1: "capture.codecAv1" }[s.codec];
    $("#codecHint").textContent = detected && !forCodec.length ? t("capture.codecMissing") : t(codecText) + (s.codec === "hevc" && !hevcPlayable ? " " + t("capture.hevcNoPreview") : "");
    $$("#encoderSelect option").forEach((o) => { o.disabled = o.value !== "auto" && detected && !forCodec.includes(o.value); });
    const names = { nvenc: "NVENC", amf: "AMF", qsv: "Quick Sync", x264: "CPU" };
    $("#encoderHint").textContent = detected ? t("capture.encoderHint", { list: forCodec.map((e) => names[e]).join(", ") || "—" }) : t("capture.encoderDetecting");
    $("#gpuScalingHint").textContent = t(state.info.win11 ? "capture.gpuWin11" : "capture.gpuWin10");
    // hotkeys
    $$("[data-hk]").forEach((b) => { if (!b.classList.contains("listening")) b.textContent = s[b.dataset.hk] || t("capture.none"); });
    // storage
    $("#folderPath").textContent = state.info.saveDir || "";
    const used = state.info.totalBytes || 0;
    const limit = s.storageLimitGb * 1024 ** 3;
    $("#usageFill").style.width = limit ? `${Math.min(100, (used / limit) * 100)}%` : "0%";
    $("#usageText").textContent = limit ? t("capture.usage", { used: fmtSize(used), limit: `${s.storageLimitGb} GB` }) : t("capture.usageUnlimited", { used: fmtSize(used) });
    $("#version").textContent = state.info.version || "";
  }

  // hotkey recorder
  const codeKey = (e) => {
    const c = e.code;
    if (/^Key[A-Z]$/.test(c)) return c.slice(3);
    if (/^Digit\d$/.test(c)) return c.slice(5);
    if (/^F\d{1,2}$/.test(c)) return c;
    if (/^Numpad\d$/.test(c)) return "Num" + c.slice(6);
    return { Space: "Space", PageUp: "PageUp", PageDown: "PageDown", Home: "Home", End: "End", Insert: "Insert", Delete: "Delete", PrintScreen: "PrintScreen", Pause: "Pause", ScrollLock: "ScrollLock" }[c] || null;
  };
  let listening = null;
  async function stopListening(btn) {
    btn.classList.remove("listening");
    listening = null;
    removeEventListener("keydown", onHotkey, true);
    await call("suspendHotkeys", { value: false });
    renderSettings();
  }
  async function onHotkey(e) {
    e.preventDefault(); e.stopPropagation();
    const btn = listening;
    if (!btn) return;
    if (e.key === "Escape") return stopListening(btn);
    if ((e.key === "Backspace" || e.key === "Delete") && !e.ctrlKey && !e.altKey && btn.dataset.hk !== "saveHotkey") {
      state.settings[btn.dataset.hk] = ""; await stopListening(btn); saveSettings(); return;
    }
    const key = codeKey(e);
    if (!key) return; // modifier alone, keep listening
    const combo = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Win", key].filter(Boolean).join("+");
    const r = await call("checkHotkey", { text: combo });
    if (!r.normalized) { btn.classList.remove("bad"); void btn.offsetWidth; btn.classList.add("bad"); btn.textContent = combo; return; }
    state.settings[btn.dataset.hk] = r.normalized;
    await stopListening(btn);
    saveSettings();
  }
  $$("[data-hk]").forEach((btn) => btn.addEventListener("click", async () => {
    if (listening) await stopListening(listening);
    listening = btn;
    btn.classList.add("listening");
    btn.textContent = t("capture.pressKeys");
    await call("suspendHotkeys", { value: true });
    addEventListener("keydown", onHotkey, true);
  }));
  addEventListener("blur", () => { if (listening) stopListening(listening); });

  // ---------- pushes ----------
  handlers.status = (s) => { state.status = s; renderStatus(); };
  handlers.info = (i) => { state.info = i; state.collections = i.collections || state.collections; renderSettings(); };
  handlers.clips = (c) => {
    state.clips = c;
    renderLibrary();
    if (page === "games") renderGames();
    if (state.current) { const cur = c.find((x) => x.name === state.current.name); if (cur) { state.current = cur; renderClipMeta(); } }
  };
  handlers.clipSaved = (r) => {
    if (r.ok) { fresh = r.name; toast(t(r.recording ? "toast.recSaved" : "toast.saved")); }
    else toast(`${t("toast.failed")}: ${r.error}`);
  };
  handlers.shotSaved = (r) => {
    if (r.ok) { fresh = r.name; toast(t("toast.shot")); }
    else toast(`${t("toast.shotFailed")}: ${r.error}`);
  };

  // ---------- app, not a browser ----------
  // no browser context menu (Back, Reload, Save as, Print, Inspect); text fields keep Cut/Copy/Paste
  addEventListener("contextmenu", (e) => { if (!e.target.closest("input, textarea, [contenteditable]")) e.preventDefault(); });
  // browser shortcuts that make no sense here (release builds also turn them off in WebView2 itself)
  addEventListener("keydown", (e) => {
    const k = e.key.toLowerCase();
    if (e.key === "F5" || e.key === "BrowserBack" || e.key === "BrowserForward" || (e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight"))
      || (e.ctrlKey && ["r", "p", "s", "f", "g", "h", "j", "u", "o", "n", "t", "w", "+", "-", "=", "0"].includes(k))) e.preventDefault();
  });
  addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });

  // ---------- boot ----------
  async function boot() {
    paintIcons();
    const r = await call("init");
    state.settings = r.settings; state.status = r.status; state.clips = r.clips; state.info = r.info; state.lang = r.info.lang || "en";
    state.collections = r.info.collections || [];
    applyTheme();
    translate();
    renderStatus(); renderLibrary(); renderSettings();
    document.body.classList.add("ready");
  }
  window.__momentsTest = { state, call, show, openClip };
  boot();
})();
