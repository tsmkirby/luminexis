"""P8-30: is the ranking robust to where the reference's law is applied?

The model applies the measured Camera Raw law to the display-encoded baseline (because that is
where every candidate sits). Camera Raw itself applies it before its tone curve. `p830_render.py`
renders a second reference variant (`lr-vibrance-oklch`) that keys the same measured law on the
encoded picture's own HSV and applies it to OKLCh chroma. This scores the candidates against both
and compares the orders: if they agree, the report's ranking does not rest on the placement.

    python bench/p830_robust.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_measure import skin_mask

BASE = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
P829 = Path("D:/Dev-temp/luminexis/P8-29/review/frames")
REF = Path("D:/Dev-temp/luminexis/P8-30/review/frames")
REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
CHROMA_BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]
HUE_BINS = 12
MIN_PIXELS = 300

CANDIDATES = [
    ("cbrgb-vibrance", P829.parent.parent / "P8-16/review/frames"),
    ("gc-vibrance", None), ("design-a-vibrance", None), ("design-b-vibrance", None),
    ("rt-vibrance", P829), ("art-vibrance", P829),
]
FOLDERS = {"cbrgb-vibrance": BASE, "gc-vibrance": BASE, "design-a-vibrance": BASE,
           "design-b-vibrance": BASE, "rt-vibrance": P829, "art-vibrance": P829}


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def rms_error(base, cand, ref, mask):
    errors, weights = [], []
    total = max(int(mask.sum()), 1)
    for lo, hi in CHROMA_BINS:
        for sector in range(HUE_BINS):
            hlo = sector * 30.0
            band = mask & (base["c"] >= lo) & (base["c"] < hi) & (base["c"] > 1e-4) \
                & (base["h"] >= hlo) & (base["h"] < hlo + 30.0)
            if band.sum() < MIN_PIXELS:
                continue
            gc = cand["c"][band] / base["c"][band]
            gr = ref["c"][band] / base["c"][band]
            e = np.log2(np.maximum(gc, 1e-3)) - np.log2(np.maximum(gr, 1e-3))
            errors.append(float(np.median(e)))
            weights.append(int(band.sum()) / total)
    if not errors:
        return None
    errors, weights = np.array(errors), np.array(weights)
    return float(np.sqrt(np.average(errors ** 2, weights=weights)))


def axes(encoded):
    _, c, h = linear_to_oklch(srgb_decode(encoded))
    return dict(c=c, h=np.degrees(h) % 360.0)


out = {}
for placement in ("lr-vibrance", "lr-vibrance-oklch"):
    scores = {}
    for scene in ("portrait", "landscape", "saturated"):
        base_encoded = load(BASE / f"{scene}-baseline.tif")
        base = axes(base_encoded)
        skin = skin_mask(base_encoded)
        mask = (base["c"] > 0.01) & ~skin
        ref = axes(load(REF / f"{scene}-{placement}-plus.tif"))
        for cid in FOLDERS:
            path = FOLDERS[cid] / f"{scene}-{cid}-plus.tif"
            if not path.is_file():
                continue
            cand = axes(load(path))
            scores.setdefault(cid, []).append(rms_error(base, cand, ref, mask))
    out[placement] = {k: float(np.mean([v for v in vals if v is not None]))
                      for k, vals in scores.items()}
    print(f"\nagainst {placement}:")
    for i, (cid, value) in enumerate(sorted(out[placement].items(), key=lambda kv: kv[1]), 1):
        print(f"  {i}. {cid:20} {value:.3f} (x{2 ** value:.2f})")

a = [k for k, _ in sorted(out["lr-vibrance"].items(), key=lambda kv: kv[1])]
b = [k for k, _ in sorted(out["lr-vibrance-oklch"].items(), key=lambda kv: kv[1])]
print(f"\nsame order under both placements: {a == b}")
print(f"  prophoto: {' < '.join(a)}")
print(f"  oklch   : {' < '.join(b)}")
(REVIEW / "robustness.json").write_text(json.dumps(dict(out=out, order_prophoto=a, order_oklch=b),
                                                  indent=1), encoding="utf8")
print(f"-> {REVIEW / 'robustness.json'}")
