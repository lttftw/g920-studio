"""Build the G920 Studio application icon.

Source of truth: assets/app-icon.svg (abstract mouse glyph, cyan/violet/pink
on a dark rounded tile).  This script rasterises it with the locally installed
Microsoft Edge in headless mode and writes:

  assets/app.ico                 multi-size Windows icon (16..256)
  docs/screenshots/app-icon.png  256 px preview for the README

Usage (from g920-studio/):
    python tools/make_icon.py
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
import os
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "assets" / "app-icon.svg"
ICO = ROOT / "assets" / "app.ico"
PREVIEW = ROOT / "docs" / "screenshots" / "app-icon.png"

EDGE_CANDIDATES = [
    Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
    Path(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
    Path(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
]

ICO_SIZES = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]


def find_browser() -> Path:
    override = os.environ.get("EDGE_BIN")
    if override and Path(override).exists():
        return Path(override)
    for candidate in EDGE_CANDIDATES:
        if candidate.exists():
            return candidate
    raise SystemExit("No Edge/Chrome found; cannot rasterise the SVG.")


def render_svg_png(svg: Path, out_png: Path, size: int = 1024) -> None:
    browser = find_browser()
    with tempfile.TemporaryDirectory(prefix="g920-icon-") as tmp:
        profile = Path(tmp) / "profile"
        cmd = [
            str(browser),
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            "--default-background-color=00000000",
            f"--user-data-dir={profile}",
            f"--window-size={size},{size}",
            f"--screenshot={out_png}",
            svg.resolve().as_uri(),
        ]
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        if not out_png.exists():
            sys.stderr.write(result.stdout + "\n" + result.stderr + "\n")
            raise SystemExit(f"Browser did not produce {out_png}")


def main() -> None:
    if not SVG.exists():
        raise SystemExit(f"Missing {SVG}")
    ICO.parent.mkdir(parents=True, exist_ok=True)
    PREVIEW.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="g920-icon-png-") as tmp:
        png = Path(tmp) / "icon-1024.png"
        render_svg_png(SVG, png)
        image = Image.open(png).convert("RGBA")
        # The SVG viewBox is square; trim any browser-added transparent border.
        image = image.crop((0, 0, min(image.size), min(image.size)))
        if image.size != (1024, 1024):
            image = image.resize((1024, 1024), Image.Resampling.LANCZOS)
        image.resize((256, 256), Image.Resampling.LANCZOS).save(PREVIEW)
        image.save(ICO, format="ICO", sizes=ICO_SIZES)
        print(f"wrote {ICO.relative_to(ROOT)} ({ICO.stat().st_size} bytes)")
        print(f"wrote {PREVIEW.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
