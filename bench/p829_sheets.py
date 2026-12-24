"""P8-29 review sheets: RawTherapee and ART beside the P8-16 candidates.

Built with GraphicsMagick, the same tool P8-16 used, so a sheet from either task reads the same
way. Frames are the P8-16 baselines plus every candidate at the same +60, so the row is "what each
engine's control does to the same picture".

    python bench/p829_sheets.py           # every sheet
    python bench/p829_sheets.py crops     # only the 100 % crops
"""
import subprocess
import sys
from pathlib import Path

from p829_rt_art import FRAMES, P816, REVIEW

SHEETS = REVIEW / "sheets"
P816_FRAMES = P816 / "review" / "frames"
GM = Path("C:/msys64/ucrt64/bin/gm.exe")
SCENES = ("portrait", "landscape", "muted", "saturated")

# Reading order: the engines' own controls first, then the P8-16 candidates they are compared with.
ORDER = ["rt-vibrance", "rt-vibrance-pastel", "rt-vibrance-noskin", "rt-saturation", "rt-labchroma",
         "art-vibrance", "art-saturation", "art-cc-saturation",
         "cbrgb-vibrance", "cbrgb-saturation", "gc-vibrance", "gc-saturation",
         "design-a-vibrance", "design-a-saturation", "design-b-vibrance", "design-b-saturation"]

SHORT = {"rt-vibrance": "RT vibrance", "rt-vibrance-pastel": "RT vibrance pastel-only",
         "rt-vibrance-noskin": "RT vibrance no-skin", "rt-saturation": "RT Exposure saturation",
         "rt-labchroma": "RT Lab chromaticity", "art-vibrance": "ART vibrance",
         "art-saturation": "ART saturation", "art-cc-saturation": "ART colour-corr saturation",
         "cbrgb-vibrance": "dt cbrgb vibrance", "cbrgb-saturation": "dt cbrgb saturation",
         "gc-vibrance": "GreyCard vibrance", "gc-saturation": "GreyCard saturation",
         "design-a-vibrance": "design A vibrance", "design-a-saturation": "design A saturation",
         "design-b-vibrance": "design B vibrance", "design-b-saturation": "design B saturation"}

# The vibrance-against-saturation pairs, one per engine family: the owner's complaint, side by side.
FAMILIES = [("RawTherapee", "rt-vibrance", "rt-saturation"),
            ("RawTherapee", "rt-vibrance", "rt-labchroma"),
            ("ART", "art-vibrance", "art-saturation"),
            ("ART", "art-vibrance", "art-cc-saturation")]


def gm(args):
    subprocess.run([str(GM)] + [str(a) for a in args], check=True, timeout=600,
                   creationflags=0x08000000)


def frame(scene, candidate, tag):
    for folder in (FRAMES, P816_FRAMES):
        path = folder / f"{scene}-{candidate}-{tag}.tif"
        if path.is_file():
            return path
    return None


def sheet(name, tiles, geometry, columns):
    staging = SHEETS / "_staging"
    staging.mkdir(parents=True, exist_ok=True)
    staged = []
    for index, (path, caption) in enumerate(tiles):
        copy = staging / f"{index:02}-{caption.replace(' ', '_').replace('%', 'pct')}.png"
        gm(["convert", path, copy])
        staged.append(copy)
    args = ["montage", "-background", "#202020", "-fill", "#e8e8e8", "-font", "Arial",
            "-pointsize", "15", "-label", "%t"]
    args += [str(p) for p in staged]
    args += ["-tile", f"{columns}x", "-geometry", geometry, str(SHEETS / f"{name}.jpg")]
    gm(args)
    for copy in staged:
        copy.unlink()
    print(name, (SHEETS / f"{name}.jpg").stat().st_size, flush=True)


def full_sheets():
    for scene in SCENES:
        for tag, word in (("plus", "+60"), ("minus", "-60")):
            tiles = [(P816_FRAMES / f"{scene}-baseline.tif", "baseline")]
            for candidate in ORDER:
                path = frame(scene, candidate, tag)
                if path is not None:
                    tiles.append((path, f"{SHORT[candidate]} {word}"))
            if len(tiles) > 1:
                sheet(f"{scene}-{tag}-p829", tiles, "420x420+4+4", 5)


def crop_sheets():
    """A 100 % crop of the centre-left third, where skin, foliage and paint detail sit."""
    for scene in SCENES:
        for tag, word in (("plus", "+60"), ("minus", "-60")):
            tiles = []
            for candidate in ["baseline"] + ORDER:
                path = (P816_FRAMES / f"{scene}-baseline.tif" if candidate == "baseline"
                        else frame(scene, candidate, tag))
                if path is None:
                    continue
                crop = SHEETS / f"_crop-{scene}-{candidate}-{tag}.png"
                gm(["convert", path, "-crop", "520x520+560+240", "+repage", crop])
                tiles.append((crop, "baseline" if candidate == "baseline"
                              else f"{SHORT[candidate]} {word}"))
            if len(tiles) > 1:
                sheet(f"{scene}-crop-{tag}-p829", tiles, "520x520+4+4", 4)
            for path, _ in tiles:
                if path.exists() and path.name.startswith("_crop"):
                    path.unlink()


def gap_sheets():
    """Vibrance beside saturation, per engine - the owner's actual complaint, in this task's engines."""
    for scene in SCENES:
        for tag, word in (("plus", "+60"), ("minus", "-60")):
            tiles = [(P816_FRAMES / f"{scene}-baseline.tif", "baseline")]
            for engine, vib, sat in FAMILIES:
                for candidate in (vib, sat):
                    path = frame(scene, candidate, tag)
                    if path is not None:
                        tiles.append((path, f"{SHORT[candidate]} {word}"))
            if len(tiles) > 1:
                sheet(f"{scene}-rt-art-vibrance-vs-saturation-{tag}", tiles, "480x480+3+3", 3)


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
