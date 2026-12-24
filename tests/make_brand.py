#!/usr/bin/env python3
"""Render the brand pictures from tests/brand.html: docs/banner.png and docs/social-preview.png. Needs Playwright."""
from pathlib import Path

from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parent.parent
with sync_playwright() as p:
    b = p.chromium.launch()
    for name, w, h in (("banner.png", 1600, 720), ("social-preview.png", 1280, 640)):
        pg = b.new_page(viewport={"width": w, "height": h}, device_scale_factor=1)
        pg.goto((root / "tests" / "brand.html").as_uri())
        pg.wait_for_timeout(1000)
        pg.screenshot(path=str(root / "docs" / name))
        print(f"docs/{name} written ({w} x {h})")
    b.close()
