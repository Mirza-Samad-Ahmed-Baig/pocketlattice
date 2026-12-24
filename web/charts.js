/* Charts for PocketLattice: plain SVG and canvas, no libraries.
 * Colours come from the CSS tokens, so both themes work; text always uses the
 * text tokens and marks carry the series colour. */
(function () {
  "use strict";
  const FL = (window.FL = window.FL || {});
  const css = (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim();
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const tipEl = () => document.getElementById("tip");

  FL.fmt = function (us) {
    if (us == null || !isFinite(us)) return "–";
    if (us >= 1000) { const ms = us / 1000; return (ms >= 100 ? ms.toFixed(0) : ms >= 10 ? ms.toFixed(1) : ms.toFixed(2)) + " ms"; }
    return (us >= 100 ? us.toFixed(0) : us.toFixed(1)) + " µs";
  };
  FL.fmtShort = function (us) { // one or two significant decimals, for big tiles
    if (us >= 1000) { const ms = us / 1000; return [ms >= 10 ? ms.toFixed(1) : ms.toFixed(2), "ms"]; }
    return [us >= 100 ? us.toFixed(0) : us.toFixed(1), "µs"];
  };
  FL.tip = function (html, x, y) {
    const t = tipEl(); t.innerHTML = html; t.hidden = false;
    const r = t.getBoundingClientRect();
    t.style.left = Math.max(8, Math.min(window.innerWidth - r.width - 8, x + 14)) + "px";
    t.style.top = Math.max(8, Math.min(window.innerHeight - r.height - 8, y + 14)) + "px";
  };
  FL.untip = function () { tipEl().hidden = true; };

  function niceTicks(max, n) {
    const raw = max / n, mag = Math.pow(10, Math.floor(Math.log10(raw))), f = raw / mag;
    const step = (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * mag, out = [];
    for (let v = 0; ; v += step) { out.push(v); if (v >= max) break; } // the last tick always covers the data
    return out;
  }
  function logTicks(lo, hi) { const out = []; for (let e = Math.ceil(Math.log10(lo)); e <= Math.floor(Math.log10(hi)); e++) out.push(Math.pow(10, e)); return out; }
  FL.logTicks = logTicks;
  FL.tickLabel = (us) => us >= 1000 ? us / 1000 + " ms" : us + " µs";
  function jitter(i) { const x = Math.sin(i * 12.9898 + 78.233) * 43758.5453; return x - Math.floor(x); } // deterministic 0..1

  function withTable(el, svgOrCanvasHtml, legendHtml, headers, rows) {
    const table = '<div class="tablewrap" hidden><table class="data"><thead><tr>' + headers.map((h) => "<th>" + esc(h) + "</th>").join("") + "</tr></thead><tbody>" +
      rows.map((r) => "<tr>" + r.map((c) => "<td>" + esc(c) + "</td>").join("") + "</tr>").join("") + "</tbody></table></div>";
    el.innerHTML = svgOrCanvasHtml + '<div class="chart-foot"><p class="legend">' + (legendHtml || "") + '</p><button type="button" class="linkbtn">Show as a table</button></div>' + table;
    const btn = el.querySelector(".linkbtn"), wrap = el.querySelector(".tablewrap");
    btn.addEventListener("click", () => { wrap.hidden = !wrap.hidden; btn.textContent = wrap.hidden ? "Show as a table" : "Hide the table"; });
  }

  /* ---- grouped horizontal bars: post-quantum against classical */
  FL.bars = function (el, rows) {
    const W = Math.max(320, el.clientWidth), left = W < 560 ? 132 : 200, right = 74, rowH = 50, top = 8, bottom = 30;
    const H = top + rows.length * rowH + bottom, pw = W - left - right;
    const max = Math.max(...rows.flatMap((r) => [r.pq, r.cl])) * 1.04, ticks = niceTicks(max, W < 560 ? 3 : 5);
    const X = (v) => left + (v / ticks[ticks.length - 1]) * pw;
    let s = `<svg viewBox="0 0 ${W} ${H}" height="${H}" role="img" aria-label="Bar chart of median time per operation, post-quantum and classical">`;
    ticks.forEach((t) => { s += `<line class="${t === 0 ? "base" : "gridl"}" x1="${X(t)}" x2="${X(t)}" y1="${top}" y2="${H - bottom}"/><text class="axis" x="${X(t)}" y="${H - 10}" text-anchor="middle">${t === 0 ? "0" : FL.tickLabel(t)}</text>`; });
    rows.forEach((r, i) => {
      const y = top + i * rowH + 9;
      s += `<text class="lab" x="${left - 14}" y="${y + 18}" text-anchor="end">${esc(r.label)}</text>`;
      [["pq", r.pq, r.pqName, "Post-quantum"], ["cl", r.cl, r.clName, "Classical"]].forEach(([k, v, name, series], j) => {
        const by = y + j * 15, bw = Math.max(2, X(v) - left), rr = Math.min(4, bw / 2);
        s += `<path class="bar" data-i="${i}" data-k="${k}" d="M${left},${by}h${bw - rr}a${rr},${rr} 0 0 1 ${rr},${rr}v${13 - 2 * rr}a${rr},${rr} 0 0 1 -${rr},${rr}h-${bw - rr}z" fill="var(--${k})"/>`;
        s += `<text class="val" x="${X(v) + 7}" y="${by + 10.5}">${FL.fmt(v)}</text>`;
        s += `<rect class="hit" data-tip="${esc(JSON.stringify({ t: r.label, n: name, s: series, k: k, v: v, o: k === "pq" ? r.cl : r.pq }))}" x="${left}" y="${by - 1}" width="${pw + right}" height="15"/>`;
      });
    });
    s += "</svg>";
    withTable(el, s, '<span><i class="sw pq"></i>Post-quantum</span><span><i class="sw cl"></i>Classical</span>',
      ["Operation", "Post-quantum", "Classical", "Ratio"], rows.map((r) => [r.label, FL.fmt(r.pq), FL.fmt(r.cl), (r.pq / r.cl).toFixed(2) + "×"]));
    el.querySelectorAll(".hit").forEach((hit) => {
      hit.addEventListener("mousemove", (e) => {
        const d = JSON.parse(hit.dataset.tip), ratio = d.k === "pq" ? d.v / d.o : d.o / d.v;
        FL.tip(`<b>${esc(d.t)}</b><div class="row"><span><span class="key" style="background:var(--${d.k})"></span>${esc(d.n)}</span><i>${FL.fmt(d.v)}</i></div><div class="row"><span>Post-quantum ÷ classical</span><i>${ratio.toFixed(2)}×</i></div>`, e.clientX, e.clientY);
      });
      hit.addEventListener("mouseleave", FL.untip);
    });
  };

  /* ---- one strip of dots on a shared log axis (used live and in the tail chart) */
  FL.strip = function (canvas, samplesUs, opt) {
    const dpr = Math.min(window.devicePixelRatio || 1, 2), w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w) return;
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    const c = canvas.getContext("2d"); c.setTransform(dpr, 0, 0, dpr, 0, 0); c.clearRect(0, 0, w, h);
    const lo = Math.log10(opt.lo), hi = Math.log10(opt.hi), X = (v) => ((Math.log10(Math.max(v, opt.lo)) - lo) / (hi - lo)) * w;
    (opt.ticks || []).forEach((t) => { c.fillStyle = css("--grid"); c.fillRect(Math.round(X(t)), 0, 1, h); });
    if (!samplesUs || !samplesUs.length) return;
    const upto = Math.round(samplesUs.length * (opt.progress == null ? 1 : opt.progress)), r = opt.r || 1.7;
    c.fillStyle = opt.color; c.globalAlpha = opt.alpha || 0.5;
    for (let i = 0; i < upto; i++) {
      c.beginPath(); c.arc(Math.min(w - r, X(samplesUs[i])), h / 2 + (jitter(i) - 0.5) * (h - 2 * r - 6), r, 0, 6.2832); c.fill();
    }
    c.globalAlpha = 1;
    if (opt.median != null && (opt.progress == null || opt.progress >= 1)) { c.fillStyle = css("--ink"); c.fillRect(Math.round(X(opt.median)) - 1, 3, 2, h - 6); }
    if (opt.p99 != null) { c.strokeStyle = css("--ink-2"); c.lineWidth = 1.5; c.setLineDash([6, 4]); c.beginPath(); c.moveTo(X(opt.p99), 2); c.lineTo(X(opt.p99), h - 2); c.stroke(); c.setLineDash([]); }
  };

  /* ---- the tail: every attestation, one row per core type */
  FL.tail = function (el, rows) {
    const all = rows.flatMap((r) => r.samples), lo = Math.pow(10, Math.floor(Math.log10(Math.min(...all)))), hi = Math.pow(10, Math.ceil(Math.log10(Math.max(...all))));
    const ticks = logTicks(lo, hi);
    let html = '<div class="tailrows">';
    rows.forEach((r, i) => {
      html += `<div class="tr-row tail" data-i="${i}" style="height:54px;grid-template-columns:190px minmax(0,1fr) 150px"><span class="tr-name"><i></i>${esc(r.label)}</span><canvas class="tailc"></canvas><span class="tr-val" style="font-size:.78rem;color:var(--ink-2)">median ${FL.fmt(r.median)}<br>99th pct. ${FL.fmt(r.p99)}</span></div>`;
    });
    html += '</div><div class="trace-axis" style="border:0;background:none;padding:0 162px 0 202px"><div class="ax">' +
      ticks.map((t) => `<span style="left:${((Math.log10(t) - Math.log10(lo)) / (Math.log10(hi) - Math.log10(lo))) * 100}%">${FL.tickLabel(t)}</span>`).join("") + "</div></div>";
    withTable(el, html, '<span><i class="sw pq"></i>One attestation</span><span><i class="tick"></i>Median</span><span><i class="tick" style="background:none;border-left:1.5px dashed var(--ink-2)"></i>99th percentile</span>',
      ["Core", "Calls", "Median", "95th percentile", "99th percentile", "Slowest"], rows.map((r) => [r.label, String(r.samples.length), FL.fmt(r.median), FL.fmt(r.p95), FL.fmt(r.p99), FL.fmt(Math.max(...r.samples))]));
    const paint = () => el.querySelectorAll(".tr-row.tail").forEach((row) => {
      const r = rows[+row.dataset.i];
      FL.strip(row.querySelector("canvas"), r.samples, { lo, hi, ticks, color: css("--pq"), median: r.median, p99: r.p99, r: 2, alpha: 0.42 });
    });
    paint(); el._repaint = paint;
    el.querySelectorAll(".tr-row.tail").forEach((row) => {
      const r = rows[+row.dataset.i];
      row.addEventListener("mousemove", (e) => FL.tip(`<b>${esc(r.label)}</b><div class="row"><span>Calls measured</span><i>${r.samples.length}</i></div><div class="row"><span>Median</span><i>${FL.fmt(r.median)}</i></div><div class="row"><span>95th percentile</span><i>${FL.fmt(r.p95)}</i></div><div class="row"><span>99th percentile</span><i>${FL.fmt(r.p99)}</i></div><div class="row"><span>Slowest</span><i>${FL.fmt(Math.max(...r.samples))}</i></div>`, e.clientX, e.clientY));
      row.addEventListener("mouseleave", FL.untip);
    });
  };

  /* ---- where this phone stands: dot plot on a log axis */
  FL.rank = function (el, items) {
    items = items.slice().sort((a, b) => a.value - b.value);
    const W = Math.max(320, el.clientWidth), narrow = W < 560, right = 84, rowH = 38;
    // room for the longest name, up to 45% of the width; longer names are shortened with an ellipsis
    const maxChars = Math.floor(((narrow ? 0.5 : 0.45) * W - 20) / 7.4);
    const short = (t) => (t.length > maxChars ? t.slice(0, maxChars - 1).trimEnd() + "…" : t);
    const left = Math.min(Math.round((narrow ? 0.5 : 0.45) * W), Math.max(150, Math.max(...items.map((d) => short(d.label).length)) * 7.4 + 24));
    const top = 6, bottom = 30, H = top + items.length * rowH + bottom, pw = W - left - right;
    const vals = items.map((d) => d.value), lo = Math.pow(10, Math.floor(Math.log10(Math.min(...vals) * 0.8))), hi = Math.pow(10, Math.ceil(Math.log10(Math.max(...vals) * 1.1)));
    const X = (v) => left + ((Math.log10(v) - Math.log10(lo)) / (Math.log10(hi) - Math.log10(lo))) * pw;
    let s = `<svg viewBox="0 0 ${W} ${H}" height="${H}" role="img" aria-label="Dot plot comparing this phone with the phones in the gallery">`;
    logTicks(lo, hi).forEach((t) => { s += `<line class="gridl" x1="${X(t)}" x2="${X(t)}" y1="${top}" y2="${H - bottom}"/><text class="axis" x="${X(t)}" y="${H - 10}" text-anchor="middle">${FL.tickLabel(t)}</text>`; });
    items.forEach((d, i) => {
      const y = top + i * rowH + rowH / 2, you = d.kind === "you";
      s += `<line class="gridl" x1="${left}" x2="${X(d.value)}" y1="${y}" y2="${y}"/>`;
      s += `<text class="lab" x="${left - 14}" y="${y + 4}" text-anchor="end" ${you ? 'font-weight="600"' : ""}>${esc(short(d.label))}</text>`;
      s += `<circle cx="${X(d.value)}" cy="${y}" r="${you ? 7 : 5.5}" fill="${you ? "var(--ref)" : "var(--ink-3)"}" stroke="var(--surface)" stroke-width="2"/>`;
      s += `<text class="val" x="${X(d.value) + 13}" y="${y + 4}">${FL.fmt(d.value)}</text>`;
      s += `<rect class="hit" data-i="${i}" x="0" y="${y - rowH / 2}" width="${W}" height="${rowH}"/>`;
    });
    s += "</svg>";
    withTable(el, s, '<span><i class="sw ref"></i>This phone</span><span><i class="sw other"></i>Phones in the gallery</span>',
      ["Device", "Attest one request", "Detail"], items.map((d) => [d.label, FL.fmt(d.value), d.detail || ""]));
    el.querySelectorAll(".hit").forEach((hit) => {
      const d = items[+hit.dataset.i];
      hit.addEventListener("mousemove", (e) => FL.tip(`<b>${esc(d.label)}</b><div class="row"><span>Attest one request</span><i>${FL.fmt(d.value)}</i></div>${d.detail ? `<div>${esc(d.detail)}</div>` : ""}`, e.clientX, e.clientY));
      hit.addEventListener("mouseleave", FL.untip);
    });
  };
})();
