"""P8-30: does the reference's own profile depend on where the law is applied?

Camera Raw applies Vibrance before its tone curve, in scene-referred linear ProPhoto. This task's
baselines are post-tone-curve, display-encoded pictures, so the model applies the same measured law
to the encoded picture. That is a placement difference, not a law difference, and the report has to
say how much it matters. Two placements are compared:

  lr-vibrance        the law keyed on HSV of linear ProPhoto of the encoded picture (the model)
  lr-vibrance-oklch  the law keyed on HSV of the encoded sRGB picture, applied to OKLCh chroma

If both rank the candidates the same way, the report's conclusions do not rest on the placement.

    python bench/p830_placement.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_measure import skin_mask

BASE = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
REF = Path("D:/Dev-temp/luminexis/P8-30/review/frames")
REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]
CANDIDATES = ["cbrgb-vibrance", "gc-vibrance", "design-a-vibrance", "design-b-vibrance",
              "rt-vibrance", "art-vibrance", "dt-velvia"]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def profile(base_c, after_c, mask):
    gains = []
    for lo, hi in BINS:
        band = mask & (base_c >= lo) & (base_c < hi)
        gains.append(float(np.median(after_c[band] / base_c[band])) if band.sum() >= 300 else None)
    filled = [g for g in gains if g is not None]
    lean = filled[0] / filled[-1] if len(filled) >= 2 else float("nan")
    return gains, lean


rows = []
for scene in ("portrait", "landscape", "saturated"):
    base = load(BASE / f"{scene}-baseline.tif")
    _, c0, _ = linear_to_oklch(srgb_decode(base))
    skin = skin_mask(base)
    mask = (c0 > 0.01) & ~skin
    print(f"{scene}: chroma-gain profile, off skin, +60")
    print(f"  {'variant':26} " + " ".join(f"{lo:.2f}-{hi:.2f}" for lo, hi in BINS) + "   lean")
    for variant, folder in [("lr-vibrance", REF), ("lr-vibrance-oklch", REF)] + \
            [(c, Path("D:/Dev-temp/luminexis/P8-16/review/frames") if c in
              ("cbrgb-vibrance", "gc-vibrance", "design-a-vibrance", "design-b-vibrance", "dt-velvia")
              else Path("D:/Dev-temp/luminexis/P8-29/review/frames")) for c in CANDIDATES]:
        path = folder / f"{scene}-{variant}-plus.tif"
        if not path.is_file():
            continue
        _, c1, _ = linear_to_oklch(srgb_decode(load(path)))
        gains, lean = profile(c0, c1, mask)
        rows.append(dict(scene=scene, variant=variant, gains=gains, lean=lean))
        print(f"  {variant:26} "
              + " ".join(f"{g:11.3f}" if g is not None else "          -" for g in gains)
              + f"   {lean:4.2f}")
    print()

(REVIEW / "placement.json").write_text(json.dumps(dict(rows=rows), indent=1), encoding="utf8")
print(f"-> {REVIEW / 'placement.json'}")
