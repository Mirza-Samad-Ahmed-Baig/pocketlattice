/* A picture of the result, 1200 x 630, for sharing. Drawn on a canvas from the
 * numbers already on screen; nothing leaves the computer unless you post it. */
(function () {
  "use strict";
  const FL = (window.FL = window.FL || {});
  const W = 1200, H = 630;
  const C = { page: "#0b0d12", surface: "#12151c", ink: "#ece8df", ink2: "#a3a8b3", ink3: "#6f7480", brass: "#d6b678", pq: "#338ced", cl: "#e76624", line: "rgba(255,255,255,0.10)" };

  function fit(ctx, text, maxWidth, font, size, min) {
    do { ctx.font = font.replace("%", size); if (ctx.measureText(text).width <= maxWidth) break; size -= 2; } while (size > min);
    return size;
  }

  /* d: { device, soc, android, pq, cl, core, demo, project } with times in microseconds */
  FL.drawCard = function (canvas, d) {
    canvas.width = W; canvas.height = H;
    const c = canvas.getContext("2d");
    c.fillStyle = C.page; c.fillRect(0, 0, W, H);

    // the lattice, quietly, on the right
    const s1 = [74, 12], s2 = [-22, 66], o = [930, 250];
    for (let i = -12; i <= 12; i++) for (let j = -12; j <= 12; j++) {
      const x = o[0] + i * s1[0] + j * s2[0], y = o[1] + i * s1[1] + j * s2[1];
      if (x < 560 || x > W + 10 || y < -10 || y > H + 10) continue;
      c.globalAlpha = 0.1 + 0.32 * Math.exp(-Math.hypot(x - o[0], y - o[1]) / 300) * Math.min(1, (x - 560) / 260);
      c.fillStyle = C.ink; c.beginPath(); c.arc(x, y, 2.2, 0, 6.2832); c.fill();
    }
    c.globalAlpha = 0.12; c.fillStyle = C.pq; c.beginPath(); c.moveTo(o[0], o[1]); c.lineTo(o[0] + s1[0], o[1] + s1[1]); c.lineTo(o[0] + s1[0] + s2[0], o[1] + s1[1] + s2[1]); c.lineTo(o[0] + s2[0], o[1] + s2[1]); c.closePath(); c.fill();
    c.globalAlpha = 1; c.strokeStyle = C.pq; c.lineWidth = 3; c.lineCap = "round";
    [s1, s2].forEach((v) => { c.beginPath(); c.moveTo(o[0], o[1]); c.lineTo(o[0] + v[0], o[1] + v[1]); c.stroke(); });
    c.fillStyle = C.ink; c.beginPath(); c.arc(o[0], o[1], 4.5, 0, 6.2832); c.fill();

    // wordmark
    c.textBaseline = "alphabetic";
    c.fillStyle = C.ink; c.font = '500 24px "Plex Sans", system-ui, sans-serif'; c.fillText("Pocket", 72, 86);
    const wsig = c.measureText("Pocket").width + 2;
    c.fillStyle = C.brass; c.font = 'italic 400 27px "Fraunces", Georgia, serif'; c.fillText("Lattice", 72 + wsig, 86);
    if (d.demo) { c.fillStyle = C.ink3; c.font = '500 15px "Plex Mono", monospace'; c.fillText("RECORDED DEMONSTRATION", 72, 124); }

    // device
    c.fillStyle = C.brass; c.font = '500 16px "Plex Mono", monospace';
    c.fillText("POST-QUANTUM CRYPTOGRAPHY ON", 72, 190);
    c.fillStyle = C.ink; const size = fit(c, d.device, 700, '400 %px "Fraunces", Georgia, serif', 66, 34);
    c.font = `400 ${size}px "Fraunces", Georgia, serif`; c.fillText(d.device, 70, 190 + 20 + size * 0.86);
    c.fillStyle = C.ink2; c.font = '400 21px "Plex Sans", system-ui, sans-serif';
    c.fillText([d.soc, d.android ? "Android " + d.android : ""].filter(Boolean).join("  ·  "), 72, 190 + 20 + size * 0.86 + 40);

    // the number
    const y0 = 418;
    c.fillStyle = C.ink2; c.font = '400 21px "Plex Sans", system-ui, sans-serif'; c.fillText("signs and seals one API request in", 72, y0 - 62);
    const txt = FL.fmtShort(d.pq);
    c.fillStyle = C.pq; c.font = 'italic 340 104px "Fraunces", Georgia, serif'; c.fillText(txt[0], 68, y0 + 34);
    const wn = c.measureText(txt[0]).width;
    c.font = 'italic 340 54px "Fraunces", Georgia, serif'; c.fillText(txt[1], 68 + wn + 14, y0 + 34);

    // post-quantum against classical
    const bx = 72, bw = 620, by = 500, max = Math.max(d.pq, d.cl);
    [["Post-quantum  ML-KEM-768 + ML-DSA-65", d.pq, C.pq], ["Classical  X25519 + ECDSA P-256", d.cl, C.cl]].forEach(([label, v, color], i) => {
      const y = by + i * 46, w = Math.max(6, (v / max) * bw);
      c.fillStyle = color; c.beginPath(); c.roundRect(bx, y, w, 16, [0, 5, 5, 0]); c.fill();
      c.fillStyle = C.ink; c.font = '500 17px "Plex Sans", system-ui, sans-serif'; c.fillText(FL.fmt(v), bx + w + 12, y + 14);
      c.fillStyle = C.ink2; c.font = '400 15px "Plex Sans", system-ui, sans-serif'; c.fillText(label, bx, y - 7);
    });

    // footer
    c.fillStyle = C.ink3; c.font = '400 15px "Plex Mono", monospace'; c.textAlign = "right";
    c.fillText(d.core ? "median, " + d.core : "median", W - 72, H - 76);
    c.fillText(d.project || "PocketLattice", W - 72, H - 50);
    c.textAlign = "left";
    c.strokeStyle = C.line; c.lineWidth = 2; c.strokeRect(1, 1, W - 2, H - 2);
  };

  FL.cardBlob = (canvas) => new Promise((ok) => canvas.toBlob(ok, "image/png"));
})();
