"""P8-30: render the Lightroom reference model on the four P8-16 baselines.

The reference is not a shipped engine - it is the measured Camera Raw 18.7 law from
`p830_lightroom.py` applied to the identical darktable baseline TIFFs every candidate in this
report was rendered from. So the reference and the candidates see the same pixels, and every table
in the report can put the reference in the same row as the candidates.

    python bench/p830_render.py            # +60 and -60 for both controls
    python bench/p830_render.py curves     # the synthetic response curves (no scenes)

Writes 16-bit sRGB TIFFs to D:/Dev-temp/luminexis/P8-30/review/frames/.
"""
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, oklch_to_linear, srgb_decode, srgb_encode
from p816_scenes import SCENES
from p830_lightroom import (apply, apply_vibrance_oklch, hue_profile, load_table, measured_curve)

P816 = Path("D:/Dev-temp/luminexis/P8-16")
ROOT = Path("D:/Dev-temp/luminexis/P8-30")
FRAMES = ROOT / "review" / "frames"
REVIEW = ROOT / "review"
SOURCE = P816 / "review" / "frames"

# The reference rows. `oklch` is the sensitivity variant: the same measured law transplanted into
# the designs' OKLCh-on-encoded space, so the report can show the ranking does not hinge on it.
CANDIDATES = [
    dict(id="lr-vibrance", control="vibrance", model="prophoto", sign=1),
    dict(id="lr-saturation", control="saturation", model="prophoto", sign=1),
    dict(id="lr-vibrance-oklch", control="vibrance", model="oklch", sign=1),
]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def save(path, encoded):
    data = np.clip(np.round(encoded * 65535.0), 0, 65535).astype(np.uint16)
    tifffile.imwrite(path, data, photometric="rgb", compression="zlib")


def render():
    FRAMES.mkdir(parents=True, exist_ok=True)
    rows = []
    for scene in SCENES:
        base_path = SOURCE / f"{scene}-baseline.tif"
        base = load(base_path)
        for candidate in CANDIDATES:
            for sign, tag in ((1, "plus"), (-1, "minus")):
                amount = 0.6 * sign
                if candidate["model"] == "oklch":
                    after = apply_vibrance_oklch(base, amount)
                else:
                    after = apply(base, candidate["control"], amount)
                path = FRAMES / f"{scene}-{candidate['id']}-{tag}.tif"
                save(path, after)
                rows.append(dict(scene=scene, candidate=candidate["id"], sign=sign,
                                 control=candidate["control"], model=candidate["model"],
                                 amount=amount, path=str(path),
                                 sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
                print(f"{scene:10} {candidate['id']:16} {tag:5} amount {amount:+.2f} "
                      f"mean abs change {np.abs(after - base).mean():.5f}", flush=True)
        # the identity row: the model at zero must be the baseline to floating-point noise
        for candidate in CANDIDATES:
            zero = (apply_vibrance_oklch(base, 0.0) if candidate["model"] == "oklch"
                    else apply(base, candidate["control"], 0.0))
            worst = float(np.abs(zero - base).max())
            if worst > 1e-12:
                raise AssertionError(f"{scene} {candidate['id']} at 0 moves the picture by {worst:.3e}")
            print(f"{scene:10} {candidate['id']:16} at 0: max abs {worst:.1e}", flush=True)
    (REVIEW / "render.json").write_text(
        json.dumps(dict(rows=rows, note="Lightroom reference model on the P8-16 baselines"),
                   indent=1), encoding="utf8")
    print(f"{len(rows)} reference renders -> {FRAMES}")


def curves():
    """The reference's own response curves, for the report's tables."""
    table = load_table()
    out = dict(
        note="Camera Raw 18.7 measured response, decoded from raw_vibrance.bin",
        knots=KNOTS_LIST,
        positive=[
            dict(amount=a,
                 hue60=measured_curve(a, 60.0, saturations=[0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82],
                                      values=[0.08, 0.16, 0.30, 0.50]),
                 hue30=measured_curve(a, 30.0, saturations=[0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82],
                                      values=[0.08, 0.16, 0.30, 0.50]))
            for a in (0.25, 0.5, 0.6, 0.75, 1.0)
        ],
        negative=[
            dict(amount=a, hue60=measured_curve(a, 60.0,
                                               saturations=[0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82],
                                               values=[0.08, 0.16, 0.30, 0.50]),
                 hue30=measured_curve(a, 30.0,
                                      saturations=[0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82],
                                      values=[0.08, 0.16, 0.30, 0.50]))
            for a in (-0.25, -0.5, -0.6, -0.75, -1.0)
        ],
        hue_window=dict(plus=hue_profile(0.6), minus=hue_profile(-0.6)),
    )
    # The synthetic OKLCh gain of the model: the space-free statement of its chroma law.
    lightnesses = [0.35, 0.50, 0.65, 0.80]
    chromas = [0.01, 0.02, 0.04, 0.06, 0.08, 0.10, 0.12]
    hues = [30.0, 60.0, 120.0, 210.0, 270.0, 330.0]
    out["oklch_gain"] = dict(
        vibrance=[dict(control="vibrance", amount=a,
                       rows=synthetic(a, "vibrance", lightnesses, chromas, hues))
                  for a in (0.6, -0.6)],
        saturation=[dict(control="saturation", amount=a,
                         rows=synthetic(a, "saturation", lightnesses, chromas, hues))
                    for a in (0.6, -0.6)])
    (REVIEW / "curves.json").write_text(json.dumps(out, indent=1), encoding="utf8")
    print(f"curves -> {REVIEW / 'curves.json'}")


KNOTS_LIST = [-1.0, -0.75, -0.5, -0.25, 0.25, 0.5, 0.75, 1.0]


def synthetic(amount, control, lightnesses, chromas, hues):
    rows = []
    for lightness in lightnesses:
        for hue in hues:
            patch = srgb_encode(oklch_to_linear(np.full(len(chromas), lightness),
                                                np.array(chromas, float),
                                                np.full(len(chromas), np.radians(hue))))
            after = apply(patch, control, amount)
            _, c0, h0 = linear_to_oklch(srgb_decode(patch))
            _, c1, h1 = linear_to_oklch(srgb_decode(after))
            gain = np.divide(c1, c0, out=np.ones_like(c1), where=c0 > 1e-4)
            drift = np.abs((np.degrees(h1 - h0) + 180.0) % 360.0 - 180.0)
            drift = np.where(c1 > 0.005, drift, 0.0)
            rows.append(dict(lightness=lightness, hue=hue, chroma=list(chromas),
                             gain=gain.tolist(), hue_drift=drift.tolist(),
                             chroma_after=c1.tolist()))
    return rows


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "curves":
        curves()
    else:
        render()
        curves()
