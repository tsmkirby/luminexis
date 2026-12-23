"""P8-30 review sheets: the Lightroom reference beside the candidates, for a photographer to judge.

Three sheets per scene, all built with GraphicsMagick `gm montage` like the other bench jobs:

  <scene>-lr-plus.jpg         baseline, Lightroom Vibrance +60, Lightroom Saturation +60, and the
                              three closest vibrance candidates beside their own saturations
  <scene>-lr-crop-plus.jpg    the same at 100 % on the detail region
  <scene>-lr-reference.jpg    the reference's own response at five slider positions per control

    python bench/p830_sheets.py            # every sheet
    python bench/p830_sheets.py reference  # only the response ladders
"""
import subprocess
import sys
from pathlib import Path

import numpy as np
import tifffile

from p816_color import oklch_to_linear, srgb_encode
from p816_scenes import SCENES
from p830_lightroom import apply

ROOT = Path("D:/Dev-temp/luminexis/P8-30")
REVIEW = ROOT / "review"
FRAMES = REVIEW / "frames"
SHEETS = REVIEW / "sheets"
P816 = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
P829 = Path("D:/Dev-temp/luminexis/P8-29/review/frames")
GM = Path("C:/msys64/ucrt64/bin/gm.exe")

# The three closest vibrance candidates and their own saturations, plus the best saturation pair.
PAIRS = [("lr", "Lightroom"), ("design-b", "design B"), ("gc", "GreyCard"), ("cbrgb", "dt cbrgb")]
EXTRA = [("art-vibrance", P829, "ART vibrance"), ("rt-vibrance", P829, "RT vibrance")]


def gm(args):
    subprocess.run([str(GM)] + [str(a) for a in args], check=True, timeout=900,
                   creationflags=0x08000000)


def label(text):
    return text.replace("%", "pct").replace("/", "-")


def sheet(name, tiles, geometry, columns):
    SHEETS.mkdir(parents=True, exist_ok=True)
    staging = SHEETS / "_staging"
    staging.mkdir(parents=True, exist_ok=True)
    staged = []
    for index, (path, caption) in enumerate(tiles):
        copy = staging / f"{index:02}-{label(caption)}.png"
        gm(["convert", path, copy])
        staged.append(copy)
    args = ["montage", "-background", "#202020", "-fill", "#e8e8e8", "-font", "Arial",
            "-pointsize", "16", "-label", "%t"]
    args += [str(p) for p in staged]
    args += ["-tile", f"{columns}x", "-geometry", geometry, str(SHEETS / f"{name}.jpg")]
    gm(args)
    for copy in staged:
        copy.unlink()
    print(name, (SHEETS / f"{name}.jpg").stat().st_size, flush=True)


def frame(scene, pair, control, tag):
    """Locate a candidate render, across the two task folders."""
    if pair == "lr":
        return FRAMES / f"{scene}-lr-{control}-{tag}.tif"
    return P816 / f"{scene}-{pair}-{control}-{tag}.tif"


def full_sheets():
    for scene in SCENES:
        tiles = [(P816 / f"{scene}-baseline.tif", "baseline")]
        tiles.append((FRAMES / f"{scene}-lr-vibrance-plus.tif", "LIGHTROOM vibrance +60"))
        tiles.append((FRAMES / f"{scene}-lr-saturation-plus.tif", "LIGHTROOM saturation +60"))
        for pair, name in PAIRS[1:]:
            for control in ("vibrance", "saturation"):
                path = frame(scene, pair, control, "plus")
                if path.is_file():
                    tiles.append((path, f"{name} {control} +60"))
        for cid, folder, name in EXTRA:
            path = folder / f"{scene}-{cid}-plus.tif"
            if path.is_file():
                tiles.append((path, f"{name} +60"))
        sheet(f"{scene}-lr-plus", tiles, "400x400+4+4", 4)


def crop_sheets():
    for scene in SCENES:
        tiles = []
        for pair, name in PAIRS:
            for control in ("vibrance", "saturation"):
                path = frame(scene, pair, control, "plus")
                if not path.is_file():
                    continue
                crop = SHEETS / f"_crop-{pair}-{control}.png"
                gm(["convert", path, "-crop", "520x520+560+240", "+repage", crop])
                tiles.append((crop, f"{name} {control}"))
        if len(tiles) > 1:
            sheet(f"{scene}-lr-crop-plus", tiles, "520x520+4+4", 4)
        for path, _ in tiles:
            if path.exists():
                path.unlink()


def ladder():
    """The reference's own response: five positions per control, on a synthetic gradient chart."""
    SHEETS.mkdir(parents=True, exist_ok=True)
    # a chart that covers the response surface: 24 hues x 6 chromas x 3 lightnesses
    hues = np.arange(24) * 15.0
    chromas = np.array([0.02, 0.04, 0.06, 0.08, 0.10, 0.12])
    lightnesses = np.array([0.40, 0.60, 0.80])
    rows = []
    for lightness in lightnesses:
        strip = []
        for hue in hues:
            patch = srgb_encode(oklch_to_linear(np.full(chromas.size, lightness), chromas,
                                                np.full(chromas.size, np.radians(hue))))
            strip.append(np.repeat(patch[None, :, :], 24, axis=0))
        rows.append(np.concatenate(strip, axis=1))
    chart = np.concatenate(rows, axis=0)
    chart_path = SHEETS / "_chart.tif"
    tifffile.imwrite(chart_path, np.clip(np.round(chart * 65535), 0, 65535).astype(np.uint16),
                     photometric="rgb")
    tiles = [(chart_path, "chart (24 hues x 6 chromas, 3 lightnesses)")]
    for control in ("vibrance", "saturation"):
        for amount in (-1.0, -0.6, -0.25, 0.25, 0.6, 1.0):
            out = apply(chart, control, amount)
            path = SHEETS / f"_chart-{control}-{amount:+.2f}.tif"
            tifffile.imwrite(path, np.clip(np.round(out * 65535), 0, 65535).astype(np.uint16),
                             photometric="rgb")
            tiles.append((path, f"LIGHTROOM {control} {amount * 100:+.0f}"))
    sheet("lightroom-response", tiles, "700x560+4+4", 4)
    for path, _ in tiles:
        if path.exists() and path.name.startswith("_chart"):
            path.unlink()


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    if mode in ("all", "full"):
        full_sheets()
    if mode in ("all", "crops"):
        crop_sheets()
    if mode in ("all", "reference"):
        ladder()


if __name__ == "__main__":
    main()
