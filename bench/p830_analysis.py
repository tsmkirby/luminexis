"""P8-30: the final analysis - per-sign ranking, excess over the reference's own floor, and the
response profile in the variable Lightroom's law actually keys on.

Three things this adds to `p830_score.py`:

1. **Per-sign ranking.** Averaging +60 and -60 hides a control that is right in one direction and
   wrong in the other (RawTherapee's vibrance is exactly that: a hard floor at Lab C = 6 means it
   does nothing to pale colour in both directions, but its *shape* above the floor differs).

2. **Excess over the floor.** The measured Camera Raw law depends on HSV value as well as
   saturation and hue, and no candidate has a value term. `p830_floor.py` measures how much the
   reference itself varies inside one chroma x hue cell; that spread is the error no candidate can
   remove. Scoring a candidate by its raw error punishes it for the reference's own variation, so
   the report quotes the excess, `sqrt(max(err^2 - floor^2, 0))`, alongside the raw number.

3. **The profile in the law's own variable.** The earlier report's "lean" bins gain by OKLCh chroma
   of the *encoded* picture. Lightroom's law keys on HSV saturation of *linear ProPhoto*, and on
   value. Binning the reference by OKLCh chroma therefore does not recover its law - measured, the
   reference's own lean on the portrait is 0.99, flatter than darktable's 1.18. So this also bins
   every candidate by ProPhoto HSV saturation, where the reference's law is monotone and where the
   candidates can be compared to it directly.

    python bench/p830_analysis.py            # writes review/analysis.json and prints the tables
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_measure import skin_mask
from p830_lightroom import encoded_to_prophoto, prophoto_hsv

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
BASE = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
P816 = Path("D:/Dev-temp/luminexis/P8-16")
P829 = Path("D:/Dev-temp/luminexis/P8-29")

SCENES = ("portrait", "landscape", "muted", "saturated")
CHROMA_BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]
SAT_BINS = [(0.00, 0.06), (0.06, 0.12), (0.12, 0.20), (0.20, 0.32), (0.32, 0.45), (0.45, 0.58),
            (0.58, 0.70), (0.70, 0.82), (0.82, 1.01)]
HUE_BINS = 12
MIN_PIXELS = 300

CANDIDATES = [
    ("cbrgb-vibrance", "vibrance", P816, "darktable color balance RGB vibrance"),
    ("cbrgb-saturation", "saturation", P816, "darktable color balance RGB saturation"),
    ("dt-vibrance", "vibrance", P816, "darktable vibrance (deprecated)"),
    ("dt-velvia", "vibrance", P816, "darktable velvia"),
    ("dt-colorequal-sat", "saturation", P816, "darktable colour equalizer saturation"),
    ("gc-vibrance", "vibrance", P816, "GreyCard vibrance"),
    ("gc-saturation", "saturation", P816, "GreyCard saturation"),
    ("rt-vibrance", "vibrance", P829, "RawTherapee vibrance"),
    ("rt-vibrance-noskin", "vibrance", P829, "RawTherapee vibrance, no skin protection"),
    ("rt-vibrance-pastel", "vibrance", P829, "RawTherapee vibrance, pastels only"),
    ("rt-saturation", "saturation", P829, "RawTherapee Exposure saturation"),
    ("rt-labchroma", "saturation", P829, "RawTherapee Lab chroma"),
    ("art-vibrance", "vibrance", P829, "ART vibrance"),
    ("art-saturation", "saturation", P829, "ART saturation"),
    ("art-cc-saturation", "saturation", P829, "ART colour-correction saturation"),
    ("design-a-vibrance", "vibrance", P816, "design A vibrance"),
    ("design-a-saturation", "saturation", P816, "design A saturation"),
    ("design-b-vibrance", "vibrance", P816, "design B vibrance"),
    ("design-b-saturation", "saturation", P816, "design B saturation"),
]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def axes(encoded):
    """Everything the scoring needs, from one frame: OKLCh chroma and hue, ProPhoto HSV."""
    rgb = srgb_decode(encoded)
    _, chroma, hue = linear_to_oklch(rgb)
    hue, sat, value = prophoto_hsv(encoded_to_prophoto(encoded))
    return dict(chroma=chroma, hue=np.degrees(hue) % 360.0, sat=sat, value=value)


def surface(base, cand, ref, mask, bins, axis):
    """Median gain error in each (bins x hue) cell, weighted by pixel share."""
    cells = []
    total = max(int(mask.sum()), 1)
    base_axis = base[axis]
    for lo, hi in bins:
        for sector in range(HUE_BINS):
            hlo = sector * 30.0
            band = mask & (base_axis >= lo) & (base_axis < hi) & (base["chroma"] > 1e-4) \
                & (base["hue"] >= hlo) & (base["hue"] < hlo + 30.0)
            count = int(band.sum())
            if count < MIN_PIXELS:
                continue
            gain_c = cand["chroma"][band] / base["chroma"][band]
            gain_r = ref["chroma"][band] / base["chroma"][band]
            err = np.log2(np.maximum(gain_c, 1e-3)) - np.log2(np.maximum(gain_r, 1e-3))
            cells.append(dict(lo=lo, hi=hi, hue_lo=hlo, count=count, share=count / total,
                              gain_candidate=float(np.median(gain_c)),
                              gain_reference=float(np.median(gain_r)),
                              error=float(np.median(err)),
                              error_abs=float(np.median(np.abs(err)))))
    if not cells:
        return None
    weights = np.array([c["share"] for c in cells])
    errors = np.array([c["error"] for c in cells])
    return dict(cells=cells, rms=float(np.sqrt(np.average(errors ** 2, weights=weights))),
                bias=float(np.average(errors, weights=weights)), coverage=float(weights.sum()))


def profile(axis_values, base_chroma, cand_chroma, mask, bins):
    rows = []
    for lo, hi in bins:
        band = mask & (axis_values >= lo) & (axis_values < hi)
        rows.append(dict(lo=lo, hi=hi, share=float(band.mean()),
                         gain=float(np.median(cand_chroma[band] / base_chroma[band]))
                         if band.sum() >= MIN_PIXELS else None))
    return rows


def main():
    floor = json.loads((REVIEW / "floor.json").read_text(encoding="utf8"))
    floor_by = {(r["scene"], r["control"], r["sign"]): r["floor_log2"] for r in floor["rows"]}
    payload = dict(rows=[], profiles=[], reference_profiles=[])
    for scene in SCENES:
        base_encoded = load(BASE / f"{scene}-baseline.tif")
        base = axes(base_encoded)
        skin = skin_mask(base_encoded)
        mask = (base["chroma"] > 0.01) & ~skin
        for sign, tag in ((1, "plus"), (-1, "minus")):
            ref = dict(control={})
            for control in ("vibrance", "saturation"):
                ref[control] = axes(load(REVIEW / "frames" / f"{scene}-lr-{control}-{tag}.tif"))
            for control in ("vibrance", "saturation"):
                r = ref[control]
                payload["reference_profiles"].append(dict(
                    scene=scene, control=control, sign=sign,
                    by_chroma=profile(base["chroma"], base["chroma"], r["chroma"], mask, CHROMA_BINS),
                    by_sat=profile(base["sat"], base["chroma"], r["chroma"], mask, SAT_BINS),
                    by_value=profile(base["value"], base["chroma"], r["chroma"], mask,
                                     [(0, .05), (.05, .10), (.10, .16), (.16, .25), (.25, .40),
                                      (.40, .60), (.60, .80), (.80, 1.01)]),
                    floor=floor_by[(scene, control, sign)]))
            for cid, control, folder, label in CANDIDATES:
                path = folder / "review" / "frames" / f"{scene}-{cid}-{tag}.tif"
                if not path.is_file():
                    continue
                cand = axes(load(path))
                r = ref[control]
                by_chroma = surface(base, cand, r, mask, CHROMA_BINS, "chroma")
                by_sat = surface(base, cand, r, mask, SAT_BINS, "sat")
                if by_chroma is None or by_sat is None:
                    continue
                fl = floor_by[(scene, control, sign)]
                excess = float(np.sqrt(max(by_chroma["rms"] ** 2 - fl ** 2, 0.0)))
                payload["rows"].append(dict(
                    scene=scene, candidate=cid, label=label, control=control, sign=sign,
                    rms=by_chroma["rms"], bias=by_chroma["bias"], floor=fl, excess=excess,
                    rms_sat=by_sat["rms"], excess_sat=float(np.sqrt(max(by_sat["rms"] ** 2 - fl ** 2, 0.0))),
                    cells=by_chroma["cells"], cells_sat=by_sat["cells"]))
                payload["profiles"].append(dict(
                    scene=scene, candidate=cid, control=control, sign=sign,
                    by_chroma=profile(base["chroma"], base["chroma"], cand["chroma"], mask, CHROMA_BINS),
                    by_sat=profile(base["sat"], base["chroma"], cand["chroma"], mask, SAT_BINS)))
        print(f"{scene:10} scored", flush=True)

    # rank separately for each sign and each control
    for sign in (1, -1):
        for control in ("vibrance", "saturation"):
            group = [r for r in payload["rows"] if r["sign"] == sign and r["control"] == control]
            agg = {}
            for r in group:
                a = agg.setdefault(r["candidate"], dict(candidate=r["candidate"], label=r["label"],
                                                       control=control, sign=sign,
                                                       rms=[], excess=[], rms_sat=[],
                                                       excess_sat=[], scenes=[]))
                a["rms"].append(r["rms"])
                a["excess"].append(r["excess"])
                a["rms_sat"].append(r["rms_sat"])
                a["excess_sat"].append(r["excess_sat"])
                a["scenes"].append(r["scene"])
            for a in agg.values():
                a["rms"] = float(np.mean(a["rms"]))
                a["excess"] = float(np.mean(a["excess"]))
                a["rms_sat"] = float(np.mean(a["rms_sat"]))
                a["excess_sat"] = float(np.mean(a["excess_sat"]))
            payload.setdefault("ranked", {})[f"{control}_{'plus' if sign > 0 else 'minus'}"] = \
                sorted(agg.values(), key=lambda a: a["rms"])
    (REVIEW / "analysis.json").write_text(json.dumps(payload, indent=1), encoding="utf8")
    print(f"\n-> {REVIEW / 'analysis.json'}")


if __name__ == "__main__":
    main()
