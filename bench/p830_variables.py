"""P8-30: does the earlier report's "lean" metric measure Lightroom's law, or a proxy for it?

The earlier report binned chroma gain by OKLCh chroma of the *encoded* picture and called the
pale/rich ratio the decisive number. The measured Camera Raw law keys on HSV saturation and value
of *linear ProPhoto*. This measures how far apart the two variables are on the four scenes, which
decides whether a bin in one is a bin in the other - and therefore whether "lean" can rank a
candidate against Lightroom at all.

    python bench/p830_variables.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_measure import skin_mask
from p830_lightroom import encoded_to_prophoto, prophoto_hsv

BASE = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
SCENES = ("portrait", "landscape", "muted", "saturated")
BINS = [(0.01, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.0)]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


rows = []
for scene in SCENES:
    base = load(BASE / f"{scene}-baseline.tif")
    _, ok_c, _ = linear_to_oklch(srgb_decode(base))
    _, ps, pv = prophoto_hsv(encoded_to_prophoto(base))
    skin = skin_mask(base)
    mask = (ok_c > 0.01) & ~skin
    print(f"{scene:10}  OKLCh chroma vs ProPhoto HSV saturation, off skin, chromatic pixels")
    print(f"  {'OKLCh bin':>12} {'pixels':>9} {'med ProS':>9} {'p5':>6} {'p95':>6} "
          f"{'med value':>10} {'corr':>6}")
    for lo, hi in BINS:
        band = mask & (ok_c >= lo) & (ok_c < hi)
        if band.sum() < 300:
            continue
        s = ps[band]
        v = pv[band]
        entry = dict(scene=scene, lo=lo, hi=hi, pixels=int(band.sum()),
                     med_sat=float(np.median(s)), p05=float(np.percentile(s, 5)),
                     p95=float(np.percentile(s, 95)), med_value=float(np.median(v)),
                     corr=float(np.corrcoef(ok_c[band], s)[0, 1]))
        rows.append(entry)
        print(f"  {lo:5.2f}-{hi:4.2f} {entry['pixels']:9d} {entry['med_sat']:9.3f} "
              f"{entry['p05']:6.3f} {entry['p95']:6.3f} {entry['med_value']:10.3f} "
              f"{entry['corr']:6.3f}")
    print()

(REVIEW / "variables.json").write_text(json.dumps(dict(rows=rows), indent=1), encoding="utf8")
print(f"-> {REVIEW / 'variables.json'}")
