/* Gallery: read data.json (built by `pocketlattice site`) and draw one row per contributed phone. */
(function () {
  "use strict";
  const FL = window.FL, $ = (id) => document.getElementById(id);
  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const bar = document.querySelector(".bar");
  window.addEventListener("scroll", () => bar.classList.toggle("scrolled", window.scrollY > 40), { passive: true });
  $("themeBtn").addEventListener("click", () => { const t = document.documentElement.dataset.theme === "dark" ? "light" : "dark"; document.documentElement.dataset.theme = t; try { localStorage.setItem("pocketlattice-theme", t); } catch (e) { /* private mode */ } window.dispatchEvent(new Event("pocketlattice-theme")); });
  try { const t = localStorage.getItem("pocketlattice-theme"); if (t === "light" || t === "dark") document.documentElement.dataset.theme = t; } catch (e) { /* private mode */ }

  fetch("data.json").then((r) => r.json()).then((data) => {
    const repo = (data.repo_url || "").replace(/\/$/, "");
    if (repo) { $("repoLink").href = repo; $("repoLink").hidden = false; $("dlLink").href = repo + "/releases/latest"; } else { $("dlLink").hidden = true; }
    const list = (data.devices || []).slice().sort((a, b) => a.attest_pq_us - b.attest_pq_us);
    const n = list.length;
    $("count").textContent = n === 0 ? "No phone has been measured yet: yours can be the first." : n === 1 ? "One phone has been measured so far. Add yours." : n + " phones have been measured so far. Add yours.";
    $("built").textContent = "Built " + (data.built_utc || "").slice(0, 10) + " from " + n + " contributed file" + (n === 1 ? "" : "s") + ".";
    if (!n) { $("rows").innerHTML = '<p class="empty">Nothing here yet. Be the first to add a phone.</p>'; return; }
    const max = Math.max(...list.map((d) => Math.max(d.attest_pq_us, d.attest_cl_us)));
    $("rows").innerHTML = list.map((d, i) => {
      const detail = [d.soc, d.android ? "Android " + d.android : "", d.core].filter(Boolean).join(" · ");
      return `<div class="row" role="row" data-i="${i}"><span class="rank" role="cell">${i + 1}</span>` +
        `<div class="who" role="cell"><b>${esc(d.name)}</b><small>${esc(detail)}${d.credit ? " · thanks to " + esc(d.credit) : ""}</small></div>` +
        `<div class="bars" role="cell" aria-hidden="true"><i style="width:${(d.attest_pq_us / max) * 100}%"></i><i class="cl" style="width:${(d.attest_cl_us / max) * 100}%"></i></div>` +
        `<div class="val" role="cell">${FL.fmt(d.attest_pq_us)}<small>${FL.fmt(d.attest_cl_us)} classical</small>${d.file ? `<a class="filelink" href="${esc(d.file)}" download>full file</a>` : ""}</div></div>`;
    }).join("");
    $("downloads").hidden = false;
    $("boardNote").textContent = "Hover a row for the tail, the efficient cores and the reply operations.";
    document.querySelectorAll(".row").forEach((row) => {
      const d = list[+row.dataset.i];
      row.addEventListener("mousemove", (e) => FL.tip(`<b>${esc(d.name)}</b>` +
        `<div class="row-t row"><span>Attest, post-quantum</span><i>${FL.fmt(d.attest_pq_us)}</i></div><div class="row"><span>Attest, classical</span><i>${FL.fmt(d.attest_cl_us)}</i></div>` +
        `<div class="row"><span>99th percentile (as an app runs)</span><i>${FL.fmt(d.attest_pq_p99_us)}</i></div>` +
        (d.attest_pq_efficient_us ? `<div class="row"><span>On an efficient core</span><i>${FL.fmt(d.attest_pq_efficient_us)}</i></div>` : "") +
        `<div class="row"><span>Open a signed reply</span><i>${FL.fmt(d.open_signed_pq_us)}</i></div><div class="row"><span>Open a bound reply</span><i>${FL.fmt(d.open_bound_pq_us)}</i></div>` +
        `<div class="row"><span>Measured</span><i>${esc((d.created_utc || "").slice(0, 10))}</i></div>`, e.clientX, e.clientY));
      row.addEventListener("mouseleave", FL.untip);
    });
  }).catch(() => { $("rows").innerHTML = '<p class="empty">The results could not be loaded.</p>'; });
})();
