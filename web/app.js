/* PocketLattice: the four steps (connect, measure, results, share). */
(function () {
  "use strict";
  const FL = window.FL;
  const $ = (id) => document.getElementById(id);
  const TOKEN = document.querySelector('meta[name="pocketlattice-token"]').content;
  const css = (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim();
  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));

  /* Every operation the benchmark reports: where it is shown and what it is called. */
  const OPS = [
    ["Key exchange", "ML-KEM-768|keygen", "ML-KEM-768 · make keys", "pq"],
    ["Key exchange", "ML-KEM-768|encaps", "ML-KEM-768 · encapsulate", "pq"],
    ["Key exchange", "ML-KEM-768|decaps", "ML-KEM-768 · decapsulate", "pq"],
    ["Key exchange", "X25519|keygen", "X25519 · make keys", "cl"],
    ["Key exchange", "X25519|encaps", "X25519 · encapsulate", "cl"],
    ["Key exchange", "X25519|decaps", "X25519 · decapsulate", "cl"],
    ["Signatures", "ML-DSA-65|keygen", "ML-DSA-65 · make keys", "pq"],
    ["Signatures", "ML-DSA-65|sign", "ML-DSA-65 · sign", "pq"],
    ["Signatures", "ML-DSA-65|verify", "ML-DSA-65 · verify", "pq"],
    ["Signatures", "ECDSA-P256|keygen", "ECDSA P-256 · make keys", "cl"],
    ["Signatures", "ECDSA-P256|sign", "ECDSA P-256 · sign", "cl"],
    ["Signatures", "ECDSA-P256|verify", "ECDSA P-256 · verify", "cl"],
    ["A whole API request", "pq-768-65|attest", "Attest · post-quantum", "pq"],
    ["A whole API request", "pq-768-65|open_reply_signed", "Open signed reply · post-quantum", "pq"],
    ["A whole API request", "pq-768-65|open_reply_bound", "Open bound reply · post-quantum", "pq"],
    ["A whole API request", "classical|attest", "Attest · classical", "cl"],
    ["A whole API request", "classical|open_reply_signed", "Open signed reply · classical", "cl"],
    ["A whole API request", "classical|open_reply_bound", "Open bound reply · classical", "cl"],
  ];
  const SHOWN = new Set(OPS.map((o) => o[1]));
  /* The schemes of a full study: OpenSSL's name, what we call it, its kind. */
  const KEMS = [["X25519", "X25519", "cl"], ["ML-KEM-512", "ML-KEM-512", "pq"], ["ML-KEM-768", "ML-KEM-768", "pq"], ["ML-KEM-1024", "ML-KEM-1024", "pq"], ["X25519MLKEM768", "X25519 with ML-KEM-768", "hy"]];
  const SIGS = [["ECDSA-P256", "ECDSA P-256", "cl"], ["Ed25519", "Ed25519", "cl"], ["ML-DSA-44", "ML-DSA-44", "pq"], ["ML-DSA-65", "ML-DSA-65", "pq"], ["ML-DSA-87", "ML-DSA-87", "pq"],
    ["ML-DSA-65+Ed25519", "ML-DSA-65 with Ed25519", "hy"], ["ML-DSA-65+ECDSA-P256", "ML-DSA-65 with ECDSA P-256", "hy"], ["SLH-DSA-SHA2-128f", "SLH-DSA-SHA2-128f", "pq"], ["SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-128s", "pq"]];
  /* TLS 1.3 handshakes: key exchange / certificates, what we call it, its kind */
  const TLS = [["TLS1.3/X25519/ECDSA-P256", "X25519 · ECDSA P-256", "cl"], ["TLS1.3/X25519MLKEM768/ECDSA-P256", "Hybrid KEM · ECDSA P-256", "hy"],
    ["TLS1.3/X25519MLKEM768/ML-DSA-44", "Hybrid KEM · ML-DSA-44", "hy"], ["TLS1.3/X25519MLKEM768/ML-DSA-65", "Hybrid KEM · ML-DSA-65", "hy"],
    ["TLS1.3/MLKEM768/ML-DSA-65", "ML-KEM-768 · ML-DSA-65", "pq"], ["TLS1.3/MLKEM1024/ML-DSA-87", "ML-KEM-1024 · ML-DSA-87", "pq"]];
  const SCHEME = Object.fromEntries(KEMS.concat(SIGS, TLS).map((x) => [x[0], x[1]]));
  const ACTION = { keygen: "make keys", encaps: "encapsulate", decaps: "decapsulate", sign: "sign", verify: "verify", hash: "hash one kilobyte", handshake_client: "handshake, client side", handshake_server: "handshake, server side", attest_sparse: "attest a request now and then", attest: "attest a request", open_reply_signed: "open a signed reply", open_reply_bound: "open a bound reply" };
  const opLabel = (name) => { const [a, b] = name.split("|"); return (SCHEME[a] || (a === "hybrid" ? "Hybrid suite" : a.replace("/1024B", ""))) + " · " + (ACTION[b] || b); };
  const MODE = { fast: "Fastest core", mid: "Middle core", mid2: "Second middle core", efficient: "Efficient core", unpinned: "As an app would run" };
  const MODE_SHORT = { fast: "fastest core", mid: "middle core", mid2: "second middle core", efficient: "efficient core", unpinned: "scheduler's choice" };
  const MODE_ORDER = ["fast", "mid", "mid2", "efficient", "unpinned"];
  const AXIS = { lo: 1, hi: 100000 }; // live trace: 1 µs to 100 ms
  const S = { step: "connect", state: null, device: null, deviceId: null, profile: "standard", hide: false, plan: null, since: 0, opsSeen: 0, rows: {}, result: null, file: null, reference: [], poll: 0, runPoll: 0, demo: false };

  async function api(path, body, tries) {
    tries = tries == null ? (body === undefined ? 3 : 1) : tries; // reads are safe to repeat
    try { return await apiOnce(path, body); }
    catch (e) { if (tries > 1 && e.network) { await new Promise((ok) => setTimeout(ok, 250)); return api(path, body, tries - 1); } throw e; }
  }
  async function apiOnce(path, body) {
    let r;
    const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), path.startsWith("/api/adb/install") ? 180000 : 12000); // never wait forever
    try { r = await fetch(path, { method: body === undefined ? "GET" : "POST", headers: { "X-PocketLattice-Token": TOKEN, "Content-Type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body), signal: ctl.signal }); }
    catch (e) { const err = new Error("PocketLattice's local server did not answer. Is the terminal window still open?"); err.network = true; throw err; }
    finally { clearTimeout(timer); }
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(j.error || "The local server did not answer (" + r.status + ").");
    return j;
  }
  let toastTimer = 0;
  function toast(msg) { const t = $("toast"); t.textContent = msg; t.hidden = false; clearTimeout(toastTimer); toastTimer = setTimeout(() => (t.hidden = true), 9000); }

  /* ------------------------------------------------------------ steps */
  const ORDER = ["connect", "measure", "results", "share"];
  function go(step, scroll) {
    S.step = step;
    ORDER.forEach((s) => { $("p-" + s).hidden = s !== step; });
    document.querySelectorAll(".rail li").forEach((li) => {
      const i = ORDER.indexOf(li.dataset.step), cur = ORDER.indexOf(step);
      li.classList.toggle("on", i === cur); li.classList.toggle("done", i < cur);
      if (i === cur) li.setAttribute("aria-current", "step"); else li.removeAttribute("aria-current");
    });
    if (scroll !== false) $("stage").scrollIntoView({ behavior: "smooth", block: "start" });
    if (step === "connect") startStatePoll(); else clearInterval(S.poll);
    if (step === "results" && S.result) requestAnimationFrame(renderResults);
  }
  document.querySelectorAll(".rail li").forEach((li) => li.addEventListener("click", () => {
    if (S.result && (li.dataset.step === "results" || li.dataset.step === "share") && S.step !== "measure") go(li.dataset.step);
  }));

  /* ------------------------------------------------------------ connect */
  function setCheck(id, state, msg) { const li = $(id); li.dataset.state = state; if (msg != null) li.querySelector(".ck-msg").textContent = msg; }
  function startStatePoll() { clearInterval(S.poll); refreshState(); S.poll = setInterval(refreshState, 1500); }

  async function refreshState() {
    let st;
    try { st = await api("/api/state" + (S.hide ? "?hide=1" : "")); } catch (e) { setCheck("ck-adb", "act", "PocketLattice's local server is not answering. Is the terminal window still open?"); return; }
    const first = !S.state; S.state = st;
    if (first) initFromState(st);
    if (st.demo_only) { setCheck("ck-adb", "ok", "Demo mode: no phone is needed"); setCheck("ck-phone", "idle", "Start the recorded run with the button above"); return; }
    const actions = $("ck-adb").querySelector(".ck-actions");
    if (!st.adb.found) {
      setCheck("ck-adb", st.adb.installing ? "wait" : "act", st.adb.installing ? "Downloading Android platform-tools from Google" : "adb is not installed on this computer yet");
      actions.hidden = !st.adb.can_download || st.adb.installing;
      setCheck("ck-phone", "idle", "Waiting for a phone"); setCheck("ck-auth", "idle");
      showDevice(null); return;
    }
    actions.hidden = true;
    setCheck("ck-adb", "ok", "Ready" + (st.adb.version ? " · " + st.adb.version.replace("Android Debug Bridge version", "adb") : ""));
    const ready = st.devices.find((d) => d.state === "device"), other = st.devices[0];
    if (ready) {
      setCheck("ck-phone", "ok", (ready.model || "A phone") + " is connected" + (st.devices.length > 1 ? " (several phones are plugged in; using this one)" : ""));
      setCheck("ck-auth", "ok", "This computer is allowed to talk to the phone");
      if (S.deviceId !== ready.id) { S.deviceId = ready.id; loadDevice(ready.id); }
    } else if (other) {
      S.deviceId = null; showDevice(null);
      if (other.state === "unauthorized") { setCheck("ck-phone", "ok", "A phone is connected"); setCheck("ck-auth", "act", "Unlock the phone and tap Allow on the “Allow USB debugging?” message"); }
      else if (other.state === "offline") { setCheck("ck-phone", "act", "The phone is connected but not answering. Unplug it and plug it in again."); setCheck("ck-auth", "idle"); }
      else { setCheck("ck-phone", "act", "The phone reports “" + other.state + "”. Unplug it, unlock it and plug it in again."); setCheck("ck-auth", "idle"); }
    } else {
      S.deviceId = null; showDevice(null);
      setCheck("ck-phone", "wait", "Waiting for a phone on the cable"); setCheck("ck-auth", "idle", "The phone will ask whether to allow this computer");
    }
  }

  function initFromState(st) {
    $("footVersion").textContent = st.version;
    const cfg = st.config || {};
    if (cfg.repo_url) { $("repoLink").href = cfg.repo_url; $("repoLink").hidden = false; }
    const seg = $("profileSeg");
    if (st.default_profile && st.profiles[st.default_profile]) S.profile = st.default_profile;
    Object.entries(st.profiles).forEach(([key, p]) => {
      const label = document.createElement("label");
      label.innerHTML = `<input type="radio" name="profile" value="${key}" ${key === S.profile ? "checked" : ""}><span><b>${esc(p.label)}</b><small>${esc(p.about)} · ${p.iterations} calls × ${p.repeats}${p.note ? "<br>" + esc(p.note) : ""}</small></span>`;
      if (p.note) label.classList.add("wide");
      label.querySelector("input").addEventListener("change", () => (S.profile = key));
      seg.appendChild(label);
    });
    if (st.demo_only) $("beginBtn").hidden = true;
    if (st.hide_model) { S.hide = true; $("hideToggle").checked = true; $("hideToggle").disabled = true; $("hideRow").classList.add("locked"); }
    if (st.demo_only) $("hideRow").hidden = true;
  }

  async function loadDevice(id) {
    try { const info = await api("/api/device?id=" + encodeURIComponent(id) + (S.hide ? "&hide=1" : "")); if (S.deviceId === id) showDevice(info); }
    catch (e) { toast("Could not read the phone's details: " + e.message); }
  }

  function clusters(cores) {
    const key = cores.every((c) => c.capacity) ? "capacity" : "max_freq_khz";
    const levels = [...new Set(cores.map((c) => c[key] || 0))].sort((a, b) => b - a);
    return cores.map((c) => { const i = levels.indexOf(c[key] || 0); return levels.length === 1 ? "fast" : i === 0 ? "fast" : i === levels.length - 1 ? "slow" : "mid"; });
  }
  function describeCores(cores) {
    const groups = new Map();
    cores.forEach((c) => { const k = (c.core || "core") + "|" + (c.max_freq_khz || 0); groups.set(k, (groups.get(k) || 0) + 1); });
    return [...groups.entries()].map(([k, n]) => { const [name, f] = k.split("|"); return n + " × " + name + (+f ? " at " + (f / 1e6).toFixed(1) + " GHz" : ""); }).join(" + ") || cores.length + " cores";
  }
  function showDevice(info) {
    S.device = info;
    $("deviceCard").hidden = !info; $("startBlock").hidden = !info || !info.supported;
    if (!info) return;
    const d = info.device;
    $("devMaker").textContent = d.model_hidden ? "Model name hidden" : d.manufacturer || "Android phone";
    $("devModel").textContent = d.model || "Unknown model";
    $("devSoc").textContent = [d.soc_manufacturer, d.soc_model].filter(Boolean).join(" ") || d.platform || "Not reported";
    $("devAndroid").textContent = d.android_release ? "Android " + d.android_release : "Not reported";
    $("devCores").textContent = describeCores(d.cores);
    $("devBattery").textContent = [info.battery_level != null ? info.battery_level + "%" : null, info.battery_temp_c != null ? info.battery_temp_c.toFixed(1) + " °C" : null].filter(Boolean).join(" · ") || "Not reported";
    const cl = clusters(d.cores), cols = d.cores.length > 4 ? 2 : 1, rows = Math.ceil(d.cores.length / cols), size = Math.min(30, 150 / rows - 6);
    const x0 = 60 - (cols * size + (cols - 1) * 6) / 2, y0 = 116 - (rows * size + (rows - 1) * 6) / 2;
    $("phCores").innerHTML = d.cores.map((c, i) => `<rect class="core ${cl[i]}" x="${x0 + (i % cols) * (size + 6)}" y="${y0 + Math.floor(i / cols) * (size + 6)}" width="${size}" height="${size}" rx="4"/>`).join("");
    const warn = $("devWarn");
    if (!info.supported) { warn.hidden = false; warn.textContent = "This phone reports the processor type “" + (d.abi || "unknown") + "”. PocketLattice currently ships a benchmark for 64-bit Arm phones (arm64-v8a) only, so it cannot measure this one yet."; }
    else if (info.battery_saver) { warn.hidden = false; warn.textContent = "Battery saver is on. It slows the processor down, so the numbers would not show what this phone can do. Turn it off in the phone's settings before measuring."; }
    else if (info.battery_temp_c != null && info.battery_temp_c >= 40) { warn.hidden = false; warn.textContent = "The battery is at " + info.battery_temp_c.toFixed(0) + " °C. A warm phone slows itself down; for a fair measurement let it cool for a few minutes first."; }
    else if (!info.has_taskset) { warn.hidden = false; warn.textContent = "This phone cannot pin a program to one core, so PocketLattice will measure it the way an app would run, without separating fast and efficient cores."; }
    else warn.hidden = true;
  }

  $("adbInstallBtn").addEventListener("click", async () => {
    $("adbInstallBtn").disabled = true; setCheck("ck-adb", "wait", "Downloading Android platform-tools from Google");
    try { await api("/api/adb/install", {}); } catch (e) { toast("The download did not work: " + e.message + " You can install Android platform-tools yourself and start PocketLattice again."); }
    $("adbInstallBtn").disabled = false; refreshState();
  });
  try { S.hide = localStorage.getItem("pocketlattice-hide-model") === "1"; } catch (e) { /* private mode */ }
  $("hideToggle").checked = S.hide;
  $("hideToggle").addEventListener("change", () => {
    S.hide = $("hideToggle").checked;
    try { localStorage.setItem("pocketlattice-hide-model", S.hide ? "1" : "0"); } catch (e) { /* private mode */ }
    const id = S.deviceId; S.deviceId = null; showDevice(null); refreshState(); void id;
  });
  $("beginBtn").addEventListener("click", () => go("connect"));
  $("demoBtn").addEventListener("click", () => startRun(true));
  $("startBtn").addEventListener("click", () => startRun(false));
  $("cancelBtn").addEventListener("click", () => api("/api/run/cancel", {}).catch(() => {}));

  /* ------------------------------------------------------------ measure */
  function buildTrace() {
    const el = $("trace"); let html = "", group = "";
    OPS.forEach(([g, key, label, k]) => {
      if (g !== group) { html += `<div class="tr-group">${esc(g)}</div>`; group = g; }
      html += `<div class="tr-row" data-op="${esc(key)}"><span class="tr-name"><i class="${k}"></i>${esc(label)}</span><canvas></canvas><span class="tr-val empty">waiting</span></div>`;
    });
    el.innerHTML = html;
    const span = Math.log10(AXIS.hi) - Math.log10(AXIS.lo);
    $("traceAxis").innerHTML = '<div class="ax">' + FL.logTicks(AXIS.lo, AXIS.hi).map((t) => `<span style="left:${(Math.log10(t / AXIS.lo) / span) * 100}%">${FL.tickLabel(t)}</span>`).join("") + "</div>";
    S.rows = {};
    el.querySelectorAll(".tr-row").forEach((row) => {
      const key = row.dataset.op, meta = OPS.find((o) => o[1] === key);
      S.rows[key] = { row, canvas: row.querySelector("canvas"), val: row.querySelector(".tr-val"), k: meta[3], label: meta[2], samples: null, op: null };
      paintRow(S.rows[key], 1);
      row.addEventListener("mousemove", (e) => { const r = S.rows[key]; if (!r.op) return; FL.tip(`<b>${esc(r.label)}</b><div class="row"><span>Median</span><i>${FL.fmt(r.op.median_us)}</i></div><div class="row"><span>95th percentile</span><i>${FL.fmt(r.op.p95_us)}</i></div><div class="row"><span>99th percentile</span><i>${FL.fmt(r.op.p99_us)}</i></div><div class="row"><span>Calls</span><i>${r.op.n}</i></div>`, e.clientX, e.clientY); });
      row.addEventListener("mouseleave", FL.untip);
    });
  }
  function paintRow(r, progress) {
    FL.strip(r.canvas, r.samples, { lo: AXIS.lo, hi: AXIS.hi, ticks: FL.logTicks(AXIS.lo, AXIS.hi), color: css(r.k === "pq" ? "--pq" : "--cl"), median: r.op ? r.op.median_us : null, progress });
  }
  function animateRow(r) {
    const t0 = performance.now(), dur = window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 520;
    cancelAnimationFrame(r.raf);
    (function frame(now) { const p = dur ? Math.min(1, (now - t0) / dur) : 1; paintRow(r, p); if (p < 1) r.raf = requestAnimationFrame(frame); })(t0);
  }
  function setProgress(frac) {
    const pct = Math.round(Math.min(1, frac) * 100);
    $("ringFg").style.strokeDashoffset = String(326.7 * (1 - Math.min(1, frac)));
    $("ringPct").textContent = pct; $("ring").setAttribute("aria-valuenow", pct);
  }

  async function startRun(demo) {
    S.demo = demo; S.since = 0; S.opsSeen = 0; S.plan = null; S.result = null;
    const body = { id: demo ? null : S.deviceId, profile: S.profile, demo, hide_model: S.hide };
    try { await api("/api/run", body); }
    catch (e) {
      // one more try after a network hiccup; if the first request did get through, the server says a run is in progress
      let failed = e;
      if (e.network) { await new Promise((ok) => setTimeout(ok, 500)); try { await api("/api/run", body); failed = null; } catch (e2) { failed = /already in progress/.test(e2.message) ? null : e2; } }
      if (failed) { toast(failed.message); return; }
    }
    $("measureTitle").textContent = demo ? "Replaying a recorded run" : "Measuring your phone";
    $("measureSub").textContent = demo ? "This is a recording of a real phone, played back so you can see how a measurement looks. Every dot is one call. Left is faster."
      : "Every dot below is one call on your phone. Left is faster. Keep the phone unlocked and on the cable.";
    $("nowPhase").textContent = "Getting ready"; $("nowDetail").innerHTML = "&nbsp;"; $("nowTemp").textContent = ""; $("nowRun").textContent = "";
    setProgress(0); go("measure"); buildTrace();
    clearInterval(S.runPoll); S.runPoll = setInterval(pollRun, 330);
  }

  let polling = false;
  async function pollRun() {
    if (polling) return; // never let two polls read the same events
    polling = true;
    let r; try { r = await api("/api/run?since=" + S.since, undefined, 1); } catch (e) { polling = false; return; }
    polling = false;
    S.since += r.events.length;
    for (const ev of r.events) handle(ev);
    if (r.status !== "running" && !r.events.length) clearInterval(S.runPoll);
  }

  function handle(ev) {
    const total = S.plan ? S.plan.total_runs * OPS_PER_RUN + (S.plan.extended_steps || 0) : 1;
    if (ev.kind === "phase") { $("nowPhase").textContent = ev.text; }
    else if (ev.kind === "plan") { S.plan = ev; }
    else if (ev.kind === "run_start") {
      $("nowPhase").textContent = MODE[ev.mode] || ev.mode;
      const m = ((S.plan && S.plan.modes) || []).find((x) => x.mode === ev.mode) || {};
      $("nowDetail").textContent = ev.cpu == null ? "Android decides which core to use, as it does for any app." : "Pinned to processor " + ev.cpu + (m.core ? ", a " + m.core : "") + (m.max_freq_khz ? " at " + (m.max_freq_khz / 1e6).toFixed(1) + " GHz" : "") + ".";
      $("nowRun").textContent = "Run " + (ev.index + 1) + " of " + ev.total;
      if (ev.battery_temp_c != null) $("nowTemp").textContent = "Battery " + ev.battery_temp_c.toFixed(1) + " °C";
    }
    else if (ev.kind === "op") {
      S.opsSeen++; setProgress(S.opsSeen / total);
      const r = S.rows[ev.name]; if (!r) return;
      r.op = ev; r.samples = ev.samples_ns.map((n) => n / 1000);
      r.val.textContent = FL.fmt(ev.median_us); r.val.classList.remove("empty");
      animateRow(r);
    }
    else if (ev.kind === "ext_start") {
      $("nowPhase").textContent = ev.text; $("nowRun").textContent = "Full study";
      $("nowDetail").textContent = ev.cpu == null ? "Android decides which core to use." : "Pinned to processor " + ev.cpu + ", the fastest kind this phone has.";
      if (ev.battery_temp_c != null) $("nowTemp").textContent = "Battery " + ev.battery_temp_c.toFixed(1) + " °C";
    }
    else if (ev.kind === "ext_op") { S.opsSeen++; setProgress(S.opsSeen / total); $("nowDetail").textContent = opLabel(ev.name) + ": " + FL.fmt(ev.median_us); }
    else if (ev.kind === "sustain") {
      S.opsSeen++; setProgress(S.opsSeen / total);
      const extra = [ev.cpu_khz ? (ev.cpu_khz / 1e6).toFixed(2) + " GHz" : null, ev.cpu_temp_c != null ? "processor " + ev.cpu_temp_c.toFixed(1) + " °C" : ev.battery_temp_dc != null ? (ev.battery_temp_dc / 10).toFixed(1) + " °C" : null].filter(Boolean).join(" · ");
      $("nowDetail").textContent = (ev.phase === "load" ? Math.round(ev.calls / 2).toLocaleString("en") + " requests attested a second" : ev.phase === "idle" ? "Resting first, to read the baseline" : "Resting again, to see it recover") + (extra ? " · " + extra : "");
    }
    else if (ev.kind === "run_end") { if (!ev.ok) toast("One run could not be completed (" + (ev.reason || "no output") + "). PocketLattice continues with the others."); else if (ev.battery_temp_c != null) $("nowTemp").textContent = "Battery " + ev.battery_temp_c.toFixed(1) + " °C"; }
    else if (ev.kind === "cooldown") { $("nowPhase").textContent = "A short pause"; $("nowDetail").textContent = "Letting the processor settle for " + Math.round(ev.seconds) + " seconds before the next run."; }
    else if (ev.kind === "cleanup") { $("nowDetail").textContent = ev.text; }
    else if (ev.kind === "done") { clearInterval(S.runPoll); setProgress(1); $("nowPhase").textContent = "Finished"; loadResult(); }
    else if (ev.kind === "error") { clearInterval(S.runPoll); toast(ev.message); go("connect"); }
    else if (ev.kind === "cancelled") { clearInterval(S.runPoll); go("connect"); }
  }
  const OPS_PER_RUN = 20; // the benchmark reports 20 operations per run (18 are drawn)

  /* ------------------------------------------------------------ results */
  async function loadResult() {
    try {
      const [res, ref] = await Promise.all([api("/api/result"), api("/api/reference").catch(() => ({ devices: [] }))]);
      S.result = res.result; S.file = res.file; S.reference = ref.devices || [];
      setTimeout(() => { if (S.result) { go("results"); prepareShare(); } }, 700);
    } catch (e) { toast("The results could not be loaded: " + e.message); }
  }
  /* "Acme" + "Acme X1" should read "Acme X1" */
  const deviceName = (d) => { const mk = (d.manufacturer || "").trim(), md = (d.model || "").trim(); return (md.toLowerCase().startsWith(mk.toLowerCase()) ? md : [mk, md].filter(Boolean).join(" ")) || "This phone"; };
  const modesOf = (R) => MODE_ORDER.filter((m) => R.summary[m]).concat(Object.keys(R.summary).filter((m) => !MODE_ORDER.includes(m)));
  const quantile = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))];

  function renderResults() {
    const R = S.result; if (!R || S.step !== "results") return;
    const main = modesOf(R)[0], sum = R.summary[main], m = (op) => sum[op].median_us;
    const name = deviceName(R.device);
    const pq = m("pq-768-65|attest"), cl = m("classical|attest");
    $("resultsTitle").innerHTML = `${esc(name)} attests a request in <em style="color:var(--pq);font-style:italic">${FL.fmt(pq)}</em>`;
    const calls = R.benchmark.iterations, runs = R.runs.filter((r) => r.mode === main).length;
    $("resultsSub").textContent = `That is ${(pq / cl).toFixed(1)} times the ${FL.fmt(cl)} it needs with today's classical cryptography, measured on its ${MODE_SHORT[main]}. Medians of ${calls} calls in each of ${runs} run${runs === 1 ? "" : "s"}, with ${R.benchmark.openssl || "OpenSSL"}.`;
    $("demoFlag").hidden = !R.demo;
    if (R.demo) $("demoFlag").textContent = "This is the recorded demonstration: a real measurement of a " + name + ", not of your phone. Connect yours to make your own.";

    const tiles = [
      ["pq", "Attest a request", pq, "classical: " + FL.fmt(cl)],
      ["pq", "Open a signed reply", m("pq-768-65|open_reply_signed"), "classical: " + FL.fmt(m("classical|open_reply_signed"))],
      ["pq", "Open a bound reply", m("pq-768-65|open_reply_bound"), "classical: " + FL.fmt(m("classical|open_reply_bound"))],
    ];
    const share = Math.min(1, m("ML-DSA-65|sign") / pq);
    $("tiles").innerHTML = tiles.map(([k, label, v, note]) => { const [n, u] = FL.fmtShort(v); return `<div class="tile ${k}"><p class="tile-label"><i class="sw ${k}"></i>${esc(label)}</p><p class="tile-value">${n}<small>${u}</small></p><p class="tile-note">${esc(note)}</p></div>`; }).join("") +
      `<div class="tile"><p class="tile-label"><i class="sw pq"></i>Share spent signing</p><p class="tile-value">${Math.round(share * 100)}<small>%</small></p><p class="tile-note">of attesting is the ML-DSA signature</p></div>`;

    FL.bars($("chartOps"), [
      { label: "Encapsulate a key", pq: m("ML-KEM-768|encaps"), cl: m("X25519|encaps"), pqName: "ML-KEM-768", clName: "X25519" },
      { label: "Decapsulate a key", pq: m("ML-KEM-768|decaps"), cl: m("X25519|decaps"), pqName: "ML-KEM-768", clName: "X25519" },
      { label: "Sign", pq: m("ML-DSA-65|sign"), cl: m("ECDSA-P256|sign"), pqName: "ML-DSA-65", clName: "ECDSA P-256" },
      { label: "Verify a signature", pq: m("ML-DSA-65|verify"), cl: m("ECDSA-P256|verify"), pqName: "ML-DSA-65", clName: "ECDSA P-256" },
      { label: "Attest a request", pq, cl, pqName: "ML-KEM-768 + ML-DSA-65", clName: "X25519 + ECDSA P-256" },
      { label: "Open a signed reply", pq: m("pq-768-65|open_reply_signed"), cl: m("classical|open_reply_signed"), pqName: "ML-KEM-768 + ML-DSA-65", clName: "X25519 + ECDSA P-256" },
      { label: "Open a bound reply", pq: m("pq-768-65|open_reply_bound"), cl: m("classical|open_reply_bound"), pqName: "ML-KEM-768", clName: "X25519" },
    ]);

    FL.tail($("chartTail"), modesOf(R).map((mode) => {
      const samples = R.runs.filter((r) => r.mode === mode).flatMap((r) => r.ops["pq-768-65|attest"].samples_ns.map((n) => n / 1000)), sorted = samples.slice().sort((a, b) => a - b);
      return { label: MODE[mode] || mode, samples, median: quantile(sorted, 0.5), p95: quantile(sorted, 0.95), p99: quantile(sorted, 0.99) };
    }));

    const you = modesOf(R).map((mode) => ({ kind: "you", label: (R.device.model || "This phone") + ", " + MODE_SHORT[mode], value: R.summary[mode]["pq-768-65|attest"].median_us, detail: R.demo ? "Recorded demonstration" : "Measured just now" }));
    const ref = S.reference.filter((d) => d.median_us && d.median_us["pq-768-65|attest"] && d.run_id !== R.run_id).map((d) => ({ kind: "ref", label: d.label, value: d.median_us["pq-768-65|attest"], detail: d.detail }));
    FL.rank($("chartRank"), you.concat(ref));
    renderExtended(R);
  }

  /* ---- the full study: every parameter set, hybrids, sizes, sustained load */
  const bytes = (n) => n.toLocaleString("en") + " B";
  function renderExtended(R) {
    const X = R.extended, block = $("extBlock");
    block.hidden = !X;
    if (!X) return;
    const core = R.summary[X.mode] || R.summary[modesOf(R)[0]];
    const med = (name) => (X.ops[name] ? X.ops[name].median_us : core[name] ? core[name].median_us : null);
    const rowsFor = (list, action) => list.map(([key, label, kind]) => ({ label, kind, value: med(key + "|" + action) })).filter((r) => r.value != null);
    const few = ["SLH-DSA-SHA2-128f|sign", "SLH-DSA-SHA2-128s|sign"].filter((k) => X.ops[k]).map((k) => X.ops[k].n);
    const sparse = med("pq-768-65|attest_sparse"), steady = med("pq-768-65|attest"), b32 = X.build32 && X.build32.ops["pq-768-65|attest"];
    $("extSub").textContent = `Measured on the ${MODE_SHORT[X.mode] || X.mode}, ${X.iterations} calls for each operation` + (few.length ? ` (${Math.min(...few)} to ${Math.max(...few)} for hash-based signing, which is slow)` : "") + "." +
      (sparse && steady ? ` Called once every quarter of a second, the way a mostly idle app would, attesting a request takes ${FL.fmt(sparse)}, ${(sparse / steady).toFixed(1)} times the back-to-back figure, because the processor slows its clock between calls.` : "") +
      (b32 && steady ? ` Built as 32-bit code it takes ${FL.fmt(b32.median_us)}, ${(b32.median_us / steady).toFixed(1)} times as long.` : "");
    FL.dots($("chartLevels"), [
      { title: "Encapsulate a key", rows: rowsFor(KEMS, "encaps") },
      { title: "Decapsulate a key", rows: rowsFor(KEMS, "decaps") },
      { title: "Sign", rows: rowsFor(SIGS, "sign") },
      { title: "Verify a signature", rows: rowsFor(SIGS, "verify") },
    ].filter((g) => g.rows.length), { aria: "Dot plot of the median time of each scheme, on a logarithmic axis" });

    const hyb = [
      ["Encapsulate a key", "X25519MLKEM768|encaps", "ML-KEM-768|encaps", "X25519|encaps", "X25519 with ML-KEM-768", "ML-KEM-768", "X25519"],
      ["Decapsulate a key", "X25519MLKEM768|decaps", "ML-KEM-768|decaps", "X25519|decaps", "X25519 with ML-KEM-768", "ML-KEM-768", "X25519"],
      ["Sign", "ML-DSA-65+Ed25519|sign", "ML-DSA-65|sign", "Ed25519|sign", "ML-DSA-65 with Ed25519", "ML-DSA-65", "Ed25519"],
      ["Verify a signature", "ML-DSA-65+Ed25519|verify", "ML-DSA-65|verify", "Ed25519|verify", "ML-DSA-65 with Ed25519", "ML-DSA-65", "Ed25519"],
      ["Attest a request", "hybrid|attest", "pq-768-65|attest", "classical|attest", "Hybrid suite", "ML-KEM-768 + ML-DSA-65", "X25519 + ECDSA P-256"],
      ["Open a signed reply", "hybrid|open_reply_signed", "pq-768-65|open_reply_signed", "classical|open_reply_signed", "Hybrid suite", "ML-KEM-768 + ML-DSA-65", "X25519 + ECDSA P-256"],
      ["Open a bound reply", "hybrid|open_reply_bound", "pq-768-65|open_reply_bound", "classical|open_reply_bound", "Hybrid suite", "ML-KEM-768", "X25519"],
    ].map(([label, h, p, c, hyName, pqName, clName]) => ({ label, hy: med(h), pq: med(p), cl: med(c), hyName, pqName, clName })).filter((r) => r.hy != null && r.pq != null && r.cl != null);
    $("hybridFigure").hidden = !hyb.length;
    if (hyb.length) FL.bars($("chartHybrid"), hyb);

    const tlsGroups = [
      { title: "The client's side", rows: rowsFor(TLS, "handshake_client") },
      { title: "The server's side", rows: rowsFor(TLS, "handshake_server") },
    ].filter((g) => g.rows.length);
    $("tlsFigure").hidden = !tlsGroups.length;
    if (tlsGroups.length) FL.dots($("chartTls"), tlsGroups, { aria: "Dot plot of the time each side spends in a TLS 1.3 handshake, on a logarithmic axis" });

    const sizes = (R.benchmark && R.benchmark.sizes) || {};
    const sizeRows = (list, field) => list.map(([key, label, kind]) => ({ label, kind, value: sizes[key] && sizes[key][field] })).filter((r) => r.value);
    const sizeGroups = [
      { title: "Public key", rows: sizeRows(KEMS.concat(SIGS), "public_key") },
      { title: "Ciphertext of a key exchange", rows: sizeRows(KEMS, "ciphertext") },
      { title: "Signature", rows: sizeRows(SIGS, "signature") },
      { title: "TLS 1.3 handshake, sent by the client", rows: sizeRows(TLS, "client_bytes") },
      { title: "TLS 1.3 handshake, sent by the server", rows: sizeRows(TLS, "server_bytes") },
    ].filter((g) => g.rows.length);
    $("figF").closest(".figure").hidden = !sizeGroups.length;
    if (sizeGroups.length) FL.dots($("chartSizes"), sizeGroups, { fmt: bytes, tick: (t) => (t >= 1000 ? t / 1000 + " kB" : t + " B"), what: "Size", aria: "Dot plot of the size in bytes of public keys, ciphertexts and signatures, on a logarithmic axis" });

    const L = X.sustained, W = L && (L.windows || []);
    $("sustainFigure").hidden = !(W && W.some((w) => w.phase === "load"));
    if (!L || $("sustainFigure").hidden) return;
    const win = L.window_s || 2, load = W.filter((w) => w.phase === "load"), rate = (w) => w.calls / win;
    const avg = (a) => a.reduce((x, y) => x + y, 0) / a.length, n = Math.max(1, Math.round(10 / win));
    const first = avg(load.slice(0, n).map(rate)), last = avg(load.slice(-n).map(rate)), change = (last - first) / first;
    const fl = load.map((w) => w.cpu_khz).filter((v) => v != null), temps = W.map((w) => w.battery_temp_dc).filter((v) => v != null);
    const chip = W.map((w) => w.cpu_temp_c).filter((v) => v != null);
    $("sustainSub").textContent = `Requests attested back to back for ${L.load_s} seconds on the ${MODE_SHORT[X.mode] || X.mode}, after ${L.idle_s} idle seconds and before ${L.rest_s} more. ` +
      (Math.abs(change) < 0.05 ? `The phone held about ${Math.round(last).toLocaleString("en")} requests a second from start to finish.`
        : `It started at ${Math.round(first).toLocaleString("en")} requests a second and ended at ${Math.round(last).toLocaleString("en")}, ${Math.abs(Math.round(change * 100))}% ${change < 0 ? "lower" : "higher"}.`) +
      (fl.length && Math.min(...fl) < 0.9 * Math.max(...fl) ? ` The processor's clock fell from ${(Math.max(...fl) / 1e6).toFixed(2)} to ${(Math.min(...fl) / 1e6).toFixed(2)} GHz.` : "") +
      (chip.length > 1 ? ` The processor went from ${chip[0].toFixed(1)} to ${Math.max(...chip).toFixed(1)} °C.` : temps.length > 1 ? ` The battery went from ${(temps[0] / 10).toFixed(1)} to ${(Math.max(...temps) / 10).toFixed(1)} °C.` : "");
    const series = (f, phases) => W.filter((w) => !phases || phases.includes(w.phase)).map((w) => ({ x: Math.round(w.t_s), y: f(w) })).filter((d) => d.y != null && isFinite(d.y));
    const zone = series((w) => (w.cpu_temp_c != null ? w.cpu_temp_c : w.zone_max_mc != null ? w.zone_max_mc / 1000 : null)), batt = series((w) => (w.battery_temp_dc != null ? w.battery_temp_dc / 10 : null));
    FL.lines($("chartSustain"), [
      { title: "Requests attested a second", points: series(rate), fmt: (v) => Math.round(v).toLocaleString("en") },
      { title: "Clock of the core it ran on", points: series((w) => (w.cpu_khz != null ? w.cpu_khz / 1e6 : null)), fmt: (v) => v.toFixed(2) + " GHz" },
      zone.length > 1 ? { title: chip.length > 1 ? "Processor temperature" : "Hottest sensor", points: zone, fmt: (v) => v.toFixed(1) + " °C", zero: false } : { title: "Battery temperature", points: batt, fmt: (v) => v.toFixed(1) + " °C", zero: false },
    ], [{ from: 0, to: L.idle_s, label: "idle", shade: true }, { from: L.idle_s, to: L.idle_s + L.load_s, label: "under load" }, { from: L.idle_s + L.load_s, to: L.idle_s + L.load_s + L.rest_s, label: "idle", shade: true }],
      { aria: "Line charts of requests per second, processor clock and temperature during the sustained-load test" });
  }

  /* ------------------------------------------------------------ share */
  function prepareShare() {
    if (!S.result) return;
    const R = S.result, cfg = (S.state && S.state.config) || {};
    $("fileName").textContent = S.file;
    const hidden = !!(R.anonymised || R.device.model_hidden);
    $("inFile1").textContent = hidden ? "The Android version (maker and model are hidden)" : "Phone maker, model and Android version";
    $("inFile2").textContent = hidden ? "The kinds of processor core (the chipset's name is hidden)" : "Chipset and its processor cores";
    const calls = R.runs.reduce((a, r) => a + Object.values(r.ops).reduce((b, o) => b + o.n, 0), 0) + (R.extended ? Object.values(R.extended.ops).reduce((b, o) => b + o.n, 0) : 0);
    $("fileInfo").textContent = `${R.runs.length} runs · ${calls.toLocaleString("en")} timed calls · about ${Math.round(JSON.stringify(R).length / 1024)} KB`;
    $("downloadBtn").href = "/api/result/download?t=" + encodeURIComponent(TOKEN);
    $("downloadBtn").setAttribute("download", S.file);
    $("reportBtn").href = "/api/result/report?t=" + encodeURIComponent(TOKEN);
    $("reportBtn").setAttribute("download", (S.file || "pocketlattice.json").replace(/\.json$/, "") + ".html");
    $("peekPre").textContent = JSON.stringify(R, (k, v) => (k === "samples_ns" && Array.isArray(v) ? `[${v.length} timings in nanoseconds]` : v), 2);
    $("creditInput").value = R.credit || "";
    drawCard();
    const name = deviceName(R.device);
    const issue = $("issueBtn"), mail = $("mailBtn");
    issue.hidden = mail.hidden = true;
    if (R.demo) { $("sendText").textContent = "This file comes from the recorded demonstration, so there is nothing to send. Connect a phone to make a measurement of your own."; return; }
    if (cfg.repo_url) {
      const body = `**Device:** ${name}\n**Chipset:** ${[R.device.soc_manufacturer, R.device.soc_model].filter(Boolean).join(" ")}\n**Android:** ${R.device.android_release}\n\nAttach the results file \`${S.file}\` by dragging it into this box.\n`;
      issue.href = cfg.repo_url.replace(/\/$/, "") + "/issues/new?title=" + encodeURIComponent("PocketLattice results: " + name) + "&body=" + encodeURIComponent(body) + "&labels=results";
      issue.hidden = false;
    }
    if (cfg.contact_email) { mail.href = "mailto:" + cfg.contact_email + "?subject=" + encodeURIComponent("PocketLattice results: " + name) + "&body=" + encodeURIComponent("The results file is attached.\n"); mail.hidden = false; }
    $("sendText").textContent = cfg.repo_url || cfg.contact_email ? "Download the file first, then attach it. Nothing is sent until you do." : "Send the downloaded file, or the report page, to the person who invited you to measure.";
  }
  function drawCard() {
    const R = S.result; if (!R) return;
    const mode = modesOf(R)[0], sum = R.summary[mode], cfg = (S.state && S.state.config) || {};
    const paint = () => FL.drawCard($("cardCanvas"), {
      device: deviceName(R.device),
      soc: [R.device.soc_manufacturer, R.device.soc_model].filter(Boolean).join(" "), android: R.device.android_release,
      pq: sum["pq-768-65|attest"].median_us, cl: sum["classical|attest"].median_us, core: MODE_SHORT[mode], demo: !!R.demo,
      project: (cfg.repo_url || "").replace(/^https?:\/\//, "") || "PocketLattice",
    });
    paint(); if (document.fonts && document.fonts.ready) document.fonts.ready.then(paint); // redraw once the bundled fonts are in
  }
  $("cardSaveBtn").addEventListener("click", async () => {
    const blob = await FL.cardBlob($("cardCanvas")), a = document.createElement("a");
    a.href = URL.createObjectURL(blob); a.download = (S.file || "pocketlattice").replace(/\.json$/, "") + ".png"; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  });
  $("cardCopyBtn").addEventListener("click", async () => {
    try { await navigator.clipboard.write([new ClipboardItem({ "image/png": await FL.cardBlob($("cardCanvas")) })]); $("cardCopyBtn").textContent = "Copied"; setTimeout(() => ($("cardCopyBtn").textContent = "Copy it"), 1800); }
    catch (e) { toast("This browser did not allow copying a picture. Use Save the picture instead."); }
  });
  /* The summary as a spreadsheet: one line per core type and operation. The JSON file stays the complete record. */
  function resultCsv(R) {
    const q = (v) => { const s = String(v == null ? "" : v); return /[",\n]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s; };
    const rows = [["device", "chipset", "android", "core_type", "operation", "runs", "calls_per_run", "median_us", "lowest_run_median_us", "highest_run_median_us", "p99_us"]];
    const chipset = [R.device.soc_manufacturer, R.device.soc_model].filter(Boolean).join(" ");
    modesOf(R).forEach((mode) => Object.entries(R.summary[mode]).forEach(([op, s]) =>
      rows.push([deviceName(R.device), chipset, R.device.android_release, mode, op, s.runs, R.benchmark.iterations, s.median_us, s.min_run_median_us, s.max_run_median_us, s.p99_us])));
    if (R.extended) Object.entries(R.extended.ops).forEach(([op, o]) =>
      rows.push([deviceName(R.device), chipset, R.device.android_release, R.extended.mode + " (full study)", op, 1, o.n, o.median_us, o.median_us, o.median_us, o.p99_us]));
    if (R.extended && R.extended.build32) Object.entries(R.extended.build32.ops).forEach(([op, o]) =>
      rows.push([deviceName(R.device), chipset, R.device.android_release, R.extended.mode + " (32-bit build)", op, 1, o.n, o.median_us, o.median_us, o.median_us, o.p99_us]));
    return rows.map((r) => r.map(q).join(",")).join("\r\n") + "\r\n";
  }
  $("csvBtn").addEventListener("click", () => {
    if (!S.result) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([resultCsv(S.result)], { type: "text/csv" })); a.download = (S.file || "pocketlattice").replace(/\.json$/, "") + ".csv"; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  });
  let creditTimer = 0;
  $("creditInput").addEventListener("input", () => {
    clearTimeout(creditTimer);
    creditTimer = setTimeout(async () => {
      const credit = $("creditInput").value.trim();
      try { await api("/api/result/credit", { credit }); if (credit) S.result.credit = credit; else delete S.result.credit; prepareShare(); $("creditInput").value = credit; } catch (e) { /* the file keeps its previous credit line */ }
    }, 500);
  });
  $("toShareBtn").addEventListener("click", () => go("share"));
  $("againBtn").addEventListener("click", () => { S.result = null; S.deviceId = null; showDevice(null); go("connect"); });

  /* ------------------------------------------------------------ theme, resize, start */
  function setTheme(t) { document.documentElement.dataset.theme = t; try { localStorage.setItem("pocketlattice-theme", t); } catch (e) { /* private mode */ } window.dispatchEvent(new Event("pocketlattice-theme")); if (S.step === "results") renderResults(); if (S.step === "measure") Object.values(S.rows).forEach((r) => paintRow(r, 1)); }
  $("themeBtn").addEventListener("click", () => setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark"));
  try { const saved = localStorage.getItem("pocketlattice-theme"); if (saved === "light" || saved === "dark") document.documentElement.dataset.theme = saved; } catch (e) { /* private mode */ }
  let resizeTimer = 0;
  window.addEventListener("resize", () => { clearTimeout(resizeTimer); resizeTimer = setTimeout(() => { if (S.step === "results") renderResults(); if (S.step === "measure") Object.values(S.rows).forEach((r) => paintRow(r, 1)); }, 150); });
  void SHOWN;

  const bar = document.querySelector(".bar");
  window.addEventListener("scroll", () => bar.classList.toggle("scrolled", window.scrollY > 40), { passive: true });
  go("connect", false);
  if (new URLSearchParams(location.search).has("demo")) startRun(true);
})();
