"""P8-30: the reference's own internal spread - the error floor no candidate can beat.

The measured Camera Raw Vibrance depends on the pixel's HSV *value* as well as its saturation and
hue (the measured grid has an 11-cell value axis, and the gain peaks around value 0.05-0.16 and
falls at both ends). None of the candidates has a value term. So part of every candidate's gain
error is not the candidate's fault: it is the reference varying inside a cell that the scoring
grid treats as one number.

This measures that spread directly - the reference's own p95/p5 gain ratio inside each
chroma x hue cell - and reports it as the floor. It also separates the two signs, because the
report ranks +60 and -60 separately: a control can be right in one direction and wrong in the
other, and averaging the two hides it.
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_measure import skin_mask

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
BASE = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
SCENES = ("portrait", "landscape", "muted", "saturated")
CHROMA_BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]
HUE_BINS = 12
MIN_PIXELS = 300


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def chroma_hue(encoded):
    _, chroma, hue = linear_to_oklch(srgb_decode(encoded))
    return chroma, np.degrees(hue) % 360.0


rows = []
for scene in SCENES:
    base = load(BASE / f"{scene}-baseline.tif")
    base_c, base_h = chroma_hue(base)
    skin = skin_mask(base)
    mask = (base_c > 0.01) & ~skin
    for control in ("vibrance", "saturation"):
        for sign, tag in ((1, "plus"), (-1, "minus")):
            ref = load(REVIEW / "frames" / f"{scene}-lr-{control}-{tag}.tif")
            ref_c, _ = chroma_hue(ref)
            spreads = []
            for lo, hi in CHROMA_BINS:
                for sector in range(HUE_BINS):
                    hlo = sector * 30.0
                    band = mask & (base_c >= lo) & (base_c < hi) & (base_c > 1e-4) \
                        & (base_h >= hlo) & (base_h < hlo + 30.0)
                    if band.sum() < MIN_PIXELS:
                        continue
                    gain = ref_c[band] / base_c[band]
                    spread = np.percentile(gain, 95) / max(np.percentile(gain, 5), 1e-6)
                    spreads.append(dict(chroma_lo=lo, chroma_hi=hi, hue_lo=hlo,
                                        p05=float(np.percentile(gain, 5)),
                                        p50=float(np.median(gain)),
                                        p95=float(np.percentile(gain, 95)),
                                        spread=float(spread), count=int(band.sum())))
            # the floor: the RMS of the log2 half-spread, i.e. what a value-blind model leaves
            errors = np.array([np.log2(max(s["p95"] / s["p50"], 1e-6)) for s in spreads])
            rows.append(dict(scene=scene, control=control, sign=sign,
                             cells=spreads,
                             floor_log2=float(np.sqrt(np.mean(errors ** 2))),
                             worst_spread=float(max(s["spread"] for s in spreads))))
            print(f"{scene:10} {control:10} {'+60' if sign > 0 else '-60'}  "
                  f"floor {rows[-1]['floor_log2']:.3f} log2 (x{2 ** rows[-1]['floor_log2']:.2f})  "
                  f"worst cell spread {rows[-1]['worst_spread']:.2f}x")

(REVIEW / "floor.json").write_text(json.dumps(dict(rows=rows), indent=1), encoding="utf8")
print(f"\n-> {REVIEW / 'floor.json'}")
