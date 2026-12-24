"""P8-16 review sheets: side-by-side images a photographer can judge.

Each sheet puts the baseline first and then every candidate at the same setting, so a row reads
left to right as "what this control does". Sheets are built with GraphicsMagick (`gm montage`),
which is the same tool the other bench jobs use.

    python bench/p816_sheets.py            # every sheet
    python bench/p816_sheets.py crops      # only the 100 % crops
"""
import json
import subprocess
import sys
from pathlib import Path

from p816_scenes import CANDIDATES, ROOT, SCENES

REVIEW = ROOT / "review"
FRAMES = REVIEW / "frames"
SHEETS = REVIEW / "sheets"
GM = Path("C:/msys64/ucrt64/bin/gm.exe")

# The order a photographer would read: darktable first, then GreyCard, then the designs.
ORDER = ["cbrgb-vibrance", "cbrgb-saturation", "dt-vibrance", "dt-velvia", "dt-colorequal-sat",
         "gc-vibrance", "gc-saturation", "design-a-vibrance", "design-a-saturation",
         "design-b-vibrance", "design-b-saturation"]

SHORT = {
    "cbrgb-vibrance": "dt cbrgb vibrance",
    "cbrgb-saturation": "dt cbrgb saturation",
    "dt-vibrance": "dt vibrance (deprecated)",
    "dt-velvia": "dt velvia",
    "dt-colorequal-sat": "dt colour equalizer",
    "gc-vibrance": "GreyCard vibrance",
    "gc-saturation": "GreyCard saturation",
    "design-a-vibrance": "design A vibrance",
    "design-a-saturation": "design A saturation",
    "design-b-vibrance": "design B vibrance",
    "design-b-saturation": "design B saturation",
}


def gm(args):
    subprocess.run([str(GM)] + [str(a) for a in args], check=True, timeout=600,
                   creationflags=0x08000000)


def label(text):
    return text.replace("%", "pct")


def sheet(name, tiles, geometry, tile_columns, title=None):
    """`tiles` is a list of (path, caption) in reading order."""
    args = ["montage", "-background", "#202020", "-fill", "#e8e8e8", "-font", "Arial",
            "-pointsize", "16", "-label", "%t"]
    # GraphicsMagick labels from the file stem, so stage a labelled copy of each tile.
    staged = []
    staging = SHEETS / "_staging"
    staging.mkdir(parents=True, exist_ok=True)
    for index, (path, caption) in enumerate(tiles):
        copy = staging / f"{index:02}-{label(caption)}.png"
        gm(["convert", path, copy])
        staged.append(copy)
    args += [str(p) for p in staged]
    args += ["-tile", f"{tile_columns}x", "-geometry", geometry, str(SHEETS / f"{name}.jpg")]
    gm(args)
    for copy in staged:
        copy.unlink()
    print(name, (SHEETS / f"{name}.jpg").stat().st_size, flush=True)


def full_sheets():
    for scene in SCENES:
        for tag, word in (("plus", "+60"), ("minus", "-60")):
            tiles = [(FRAMES / f"{scene}-baseline.tif", "baseline")]
            for cid in ORDER:
                path = FRAMES / f"{scene}-{cid}-{tag}.tif"
                if path.is_file():
                    tiles.append((path, f"{SHORT[cid]} {word}"))
            if len(tiles) > 1:
                sheet(f"{scene}-{tag}", tiles, "440x440+4+4", 4)


def crop_sheets():
    """A 100 % crop of the centre-left third, where skin, foliage and paint detail sit."""
    for scene in SCENES:
        base = FRAMES / f"{scene}-baseline.tif"
        probe = base
        for tag, word in (("plus", "+60"), ("minus", "-60")):
            tiles = []
            for cid in ["baseline"] + ORDER:
                path = FRAMES / f"{scene}-{cid}-{tag}.tif"
                if cid == "baseline":
                    path = base
                if not path.is_file():
                    continue
                crop = SHEETS / f"_crop-{path.stem}.png"
                gm(["convert", path, "-crop", "520x520+560+240", "+repage", crop])
                tiles.append((crop, "baseline" if cid == "baseline" else f"{SHORT[cid]} {word}"))
            if len(tiles) > 1:
                sheet(f"{scene}-crop-{tag}", tiles, "520x520+4+4", 3)
            for path, _ in tiles:
                if path.exists():
                    path.unlink()


def gap_sheets():
    """Vibrance against saturation, side by side, per engine - the owner's actual complaint."""
    families = {"darktable color balance RGB": ("cbrgb-vibrance", "cbrgb-saturation"),
                "GreyCard": ("gc-vibrance", "gc-saturation"),
                "design A": ("design-a-vibrance", "design-a-saturation"),
                "design B": ("design-b-vibrance", "design-b-saturation")}
    for scene in SCENES:
        tiles = [(FRAMES / f"{scene}-baseline.tif", "baseline")]
        for family, (vib, sat) in families.items():
            for tag, word in (("plus", "+60"), ("minus", "-60")):
                for cid in (vib, sat):
                    path = FRAMES / f"{scene}-{cid}-{tag}.tif"
                    if path.is_file():
                        tiles.append((path, f"{family.split()[-1]} {SHORT[cid].split()[-1]} {word}"))
        if len(tiles) > 1:
            sheet(f"{scene}-vibrance-vs-saturation", tiles, "380x380+3+3", 4)


def main():
    SHEETS.mkdir(parents=True, exist_ok=True)
    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    if mode in ("all", "full"):
        full_sheets()
    if mode in ("all", "crops"):
        crop_sheets()
    if mode in ("all", "gaps"):
        gap_sheets()


if __name__ == "__main__":
    main()
