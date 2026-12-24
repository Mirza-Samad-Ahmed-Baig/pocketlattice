#!/usr/bin/env python3
"""Regenerate the README pictures from running copies of PocketLattice.

    python tests/make_docs.py <demo url> <connect url> <gallery url>

<demo url>: pocketlattice --demo;  <connect url>: pocketlattice with the stand-in for adb (FAKE_LOOK=phone);
<gallery url>: the output of `pocketlattice site`, served by any static server.
Needs Playwright and Pillow.
"""
import base64
import io
import sys
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

demo, connect, gallery = sys.argv[1:4]
docs = Path(__file__).resolve().parent.parent / "docs"
docs.mkdir(exist_ok=True)

with sync_playwright() as p:
    b = p.chromium.launch()

    # hero, measure, results, share and the animated demo
    pg = b.new_page(viewport={"width": 1280, "height": 760}, device_scale_factor=1)
    pg.goto(demo)
    pg.wait_for_timeout(8600)  # the short-basis phase of the hero animation
    pg.screenshot(path=str(docs / "hero.png"))
    frames = [pg.screenshot()] * 8
    pg.click("#demoBtn")
    pg.wait_for_timeout(900)
    pg.evaluate("document.getElementById('p-measure').scrollIntoView({block: 'start'}); window.scrollBy(0, -70)")
    for i in range(46):
        pg.wait_for_timeout(220)
        frames.append(pg.screenshot())
        if i == 30:
            pg.locator("#p-measure").screenshot(path=str(docs / "measure.png"))
    pg.wait_for_selector("#p-results:not([hidden])", timeout=120000)
    pg.wait_for_timeout(1500)
    pg.locator("#p-results").screenshot(path=str(docs / "results.png"))
    pg.evaluate("document.getElementById('p-results').scrollIntoView({block: 'start'}); window.scrollBy(0, -70)")
    pg.wait_for_timeout(700)
    frames += [pg.screenshot()] * 10
    for y in (420, 840, 1240):
        pg.evaluate(f"window.scrollBy({{top: 420, behavior: 'instant'}})")
        pg.wait_for_timeout(250)
        frames += [pg.screenshot()] * 7
    pg.click("#toShareBtn")
    pg.wait_for_timeout(1500)
    pg.locator("#p-share").screenshot(path=str(docs / "share.png"))
    card = pg.evaluate("document.getElementById('cardCanvas').toDataURL('image/png')")
    (docs / "card.png").write_bytes(base64.b64decode(card.split(",")[1]))

    imgs = [Image.open(io.BytesIO(f)).convert("RGB").resize((960, 570), Image.LANCZOS) for f in frames]
    pal = imgs[len(imgs) // 2].quantize(colors=128, method=Image.MEDIANCUT)
    imgs = [im.quantize(palette=pal, dither=Image.NONE) for im in imgs]
    imgs[0].save(docs / "demo.gif", save_all=True, append_images=imgs[1:], duration=180, loop=0, optimize=True)

    # the connect step, with the stand-in phone
    pg = b.new_page(viewport={"width": 1280, "height": 900}, device_scale_factor=1)
    pg.goto(connect)
    pg.click("#beginBtn")
    pg.wait_for_selector("#deviceCard:not([hidden])", timeout=30000)
    pg.wait_for_timeout(1500)
    pg.locator("#p-connect").screenshot(path=str(docs / "connect.png"))

    # the gallery page
    pg = b.new_page(viewport={"width": 1280, "height": 860}, device_scale_factor=1)
    pg.goto(gallery)
    pg.wait_for_timeout(1500)
    pg.evaluate("document.getElementById('board').scrollIntoView({block: 'start'}); window.scrollBy(0, -70)")
    pg.wait_for_timeout(600)
    pg.screenshot(path=str(docs / "gallery.png"))
    b.close()

for f in sorted(docs.iterdir()):
    print(f"{f.name:<14} {f.stat().st_size / 1024:8.0f} KB")
