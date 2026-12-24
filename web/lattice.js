/* Hero illustration: one lattice, two descriptions of it.
 *
 * The dots never move. The two blue arrows are a basis of the lattice; they glide
 * between a long, skewed basis and a short, nearly square one. Both describe
 * exactly the same dots. Recovering the short basis from the long one is the
 * kind of problem that ML-KEM and ML-DSA rest on. */
(function () {
  "use strict";
  const canvas = document.getElementById("lattice");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let w = 0, h = 0, dpr = 1, raf = 0, t0 = performance.now(), visible = true;

  // short basis (pixels, before scaling) and the integer change of basis to the long one
  const S1 = [74, 12], S2 = [-22, 66];
  const U = [[3, 2], [4, 3]]; // determinant 1, so the long basis spans the same lattice
  const L1 = [U[0][0] * S1[0] + U[0][1] * S2[0], U[0][0] * S1[1] + U[0][1] * S2[1]];
  const L2 = [U[1][0] * S1[0] + U[1][1] * S2[0], U[1][0] * S1[1] + U[1][1] * S2[1]];

  function css(name) { return getComputedStyle(document.documentElement).getPropertyValue(name).trim(); }
  function resize() {
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    w = canvas.clientWidth; h = canvas.clientHeight;
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    draw(performance.now());
  }
  const ease = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  const mix = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];

  function arrow(o, v, color, width) {
    const x = o[0] + v[0], y = o[1] + v[1], a = Math.atan2(v[1], v[0]), s = 9;
    ctx.strokeStyle = color; ctx.fillStyle = color; ctx.lineWidth = width; ctx.lineCap = "round";
    ctx.beginPath(); ctx.moveTo(o[0], o[1]); ctx.lineTo(x, y); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(x - s * Math.cos(a - 0.42), y - s * Math.sin(a - 0.42)); ctx.lineTo(x - s * Math.cos(a + 0.42), y - s * Math.sin(a + 0.42)); ctx.closePath(); ctx.fill();
  }

  function draw(now) {
    const ink = css("--ink") || "#ece8df", pq = css("--pq") || "#338ced";
    const scale = Math.max(0.62, Math.min(1.15, w / 1250));
    const s1 = [S1[0] * scale, S1[1] * scale], s2 = [S2[0] * scale, S2[1] * scale];
    const origin = [w * (w > 900 ? 0.66 : 0.72), h * 0.5];
    const sec = (now - t0) / 1000;
    ctx.clearRect(0, 0, w, h);

    // lattice points, brighter near the origin, with a slow ripple
    const det = s1[0] * s2[1] - s1[1] * s2[0];
    const reach = Math.hypot(w, h);
    const n = Math.ceil(reach / Math.min(Math.hypot(...s1), Math.hypot(...s2))) + 2;
    ctx.fillStyle = ink;
    for (let i = -n; i <= n; i++) {
      for (let j = -n; j <= n; j++) {
        const x = origin[0] + i * s1[0] + j * s2[0], y = origin[1] + i * s1[1] + j * s2[1];
        if (x < -10 || x > w + 10 || y < -10 || y > h + 10) continue;
        const d = Math.hypot(x - origin[0], y - origin[1]);
        const ripple = reduce ? 0 : 0.5 + 0.5 * Math.sin(d / 46 - sec * 1.15);
        const fadeLeft = Math.min(1, Math.max(0.1, (x - w * 0.18) / (w * 0.42))); // keep the text side quiet
        ctx.globalAlpha = (0.14 + 0.34 * Math.exp(-d / (reach * 0.3)) + 0.2 * ripple * Math.exp(-d / (reach * 0.42))) * fadeLeft;
        ctx.beginPath(); ctx.arc(x, y, 1.7 * scale + 0.5, 0, 6.2832); ctx.fill();
      }
    }
    ctx.globalAlpha = 1;
    void det;

    // the basis: 0 = long, 1 = short; hold at each end
    const period = 13, p = (sec % period) / period;
    let k = reduce ? 1 : p < 0.14 ? 0 : p < 0.5 ? ease((p - 0.14) / 0.36) : p < 0.86 ? 1 : 1 - ease((p - 0.86) / 0.14);
    const b1 = mix([L1[0] * scale, L1[1] * scale], s1, k), b2 = mix([L2[0] * scale, L2[1] * scale], s2, k);
    // fundamental cell
    ctx.beginPath(); ctx.moveTo(origin[0], origin[1]); ctx.lineTo(origin[0] + b1[0], origin[1] + b1[1]);
    ctx.lineTo(origin[0] + b1[0] + b2[0], origin[1] + b1[1] + b2[1]); ctx.lineTo(origin[0] + b2[0], origin[1] + b2[1]); ctx.closePath();
    ctx.fillStyle = pq; ctx.globalAlpha = 0.1; ctx.fill();
    ctx.globalAlpha = 0.35; ctx.strokeStyle = pq; ctx.lineWidth = 1; ctx.setLineDash([4, 5]); ctx.stroke(); ctx.setLineDash([]);
    ctx.globalAlpha = 1;
    arrow(origin, b1, pq, 2.2); arrow(origin, b2, pq, 2.2);
    ctx.fillStyle = ink; ctx.beginPath(); ctx.arc(origin[0], origin[1], 3.6, 0, 6.2832); ctx.fill();

    // caption that follows the state
    ctx.font = '500 11px "Plex Mono", ui-monospace, monospace'; ctx.fillStyle = ink; ctx.globalAlpha = 0.62;
    const label = k < 0.08 ? "a long basis" : k > 0.92 ? "a short basis, same lattice" : "reducing";
    ctx.textAlign = "right"; ctx.fillText(label, origin[0] - 14, origin[1] + 4); ctx.textAlign = "left";
    ctx.globalAlpha = 1;
  }

  function loop(now) { draw(now); if (visible && !reduce) raf = requestAnimationFrame(loop); }
  new ResizeObserver(resize).observe(canvas);
  new IntersectionObserver((e) => { visible = e[0].isIntersecting; cancelAnimationFrame(raf); if (visible && !reduce) raf = requestAnimationFrame(loop); }).observe(canvas);
  window.addEventListener("pocketlattice-theme", () => draw(performance.now()));
  resize();
  if (!reduce) raf = requestAnimationFrame(loop);
})();
