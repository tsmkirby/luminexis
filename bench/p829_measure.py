"""P8-29 measurement: RawTherapee and ART, with exactly the P8-16 metrics.

Reuses `p816_measure.summarise` and `p816_profile.profile` unchanged, so every number is directly
comparable with the P8-16 rows: same baseline, same dE2000, same skin gate, same clip tolerance,
same chroma bins. Adds the identity (pass-through) check, which bounds how much of any difference
is the engine's pipeline rather than its vibrance/saturation operator.

    python bench/p829_measure.py            # measurements + gaps + profiles
    python bench/p829_measure.py merge      # merged P8-16 + P8-29 tables, for the report
"""
import json
import sys
from pathlib import Path

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, linear_to_oklch, srgb_decode
from p816_design import SKIN_CENTRE, SKIN_OUTER
from p816_measure import clipped, skin_mask, summarise
from p829_rt_art import CANDIDATES, FRAMES, P816, REVIEW, SCENES

BASE = P816 / "review" / "frames"
P816_MEASURE = P816 / "review" / "measurements.json"
P816_PROFILE = P816 / "review" / "chroma-profile.json"
BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]

# The vibrance-versus-saturation pairs, one per family, so the gap is measured the same way P8-16
# measured it for darktable, GreyCard and the two designs.
FAMILIES = {"RawTherapee Vibrance vs Exposure saturation": ("rt-vibrance", "rt-saturation"),
            "RawTherapee Vibrance vs Lab chromaticity": ("rt-vibrance", "rt-labchroma"),
            "ART Saturation/Vibrance": ("art-vibrance", "art-saturation")}


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def profile(base_c, after_c, mask):
    """The P8-16 chroma-gain profile, verbatim."""
    rows = []
    for lo, hi in BINS:
        band = mask & (base_c >= lo) & (base_c < hi) & (base_c > 1e-4)
        if band.sum() < 500:
            rows.append(dict(lo=lo, hi=hi, share=float(band.mean()), gain=None))
            continue
        rows.append(dict(lo=lo, hi=hi, share=float(band.mean()),
                         gain=float(np.median(after_c[band] / base_c[band]))))
    filled = [r["gain"] for r in rows if r["gain"] is not None]
    lean = (filled[0] / filled[-1]) if len(filled) >= 2 and filled[-1] > 1e-6 else None
    return rows, lean


def measure():
    rows, identities = [], []
    for scene in SCENES:
        base = load(BASE / f"{scene}-baseline.tif")
        for engine in ("rt", "art"):
            path = FRAMES / f"{scene}-{engine}-identity.tif"
            if path.is_file():
                after = load(path)
                de = delta_e_2000(linear_to_lab(srgb_decode(base)),
                                  linear_to_lab(srgb_decode(after)))
                identities.append(dict(scene=scene, engine=engine,
                                       max_abs=float(np.abs(base - after).max()),
                                       de_mean=float(de.mean()),
                                       de_p95=float(np.percentile(de, 95)),
                                       de_max=float(de.max()),
                                       clip_increase=float((clipped(after).any(-1)
                                                            & ~clipped(base).any(-1)).mean())))
        for candidate in CANDIDATES:
            for sign, tag in ((1, "plus"), (-1, "minus")):
                path = FRAMES / f"{scene}-{candidate['id']}-{tag}.tif"
                if not path.is_file():
                    print(f"missing {path.name}")
                    continue
                row = dict(scene=scene, candidate=candidate["id"], control=candidate["control"],
                           sign=sign, label=candidate["label"], cite=candidate["cite"],
                           engine=candidate["engine"], **summarise(base, load(path)))
                rows.append(row)
                print(f"{scene:10} {candidate['id']:20} {tag:5} dE {row['de_mean']:6.2f} "
                      f"skin dE {row['skin_de_mean']:5.2f} hue {row['skin_hue_deg_mean']:4.2f} "
                      f"clip+{row['clip_increase'] * 100:5.2f}% "
                      f"lowgain {row['low_chroma_gain']:.3f} highgain {row['high_chroma_gain']:.3f} "
                      f"ratio {row['gain_ratio']:.2f}", flush=True)

    gaps = []
    for scene in SCENES:
        for family, (vib, sat) in FAMILIES.items():
            for sign, tag in ((1, "plus"), (-1, "minus")):
                a, b = FRAMES / f"{scene}-{vib}-{tag}.tif", FRAMES / f"{scene}-{sat}-{tag}.tif"
                if not (a.is_file() and b.is_file()):
                    continue
                de = delta_e_2000(linear_to_lab(srgb_decode(load(a))),
                                  linear_to_lab(srgb_decode(load(b))))
                gaps.append(dict(scene=scene, family=family, sign=sign,
                                 de_mean=float(de.mean()), de_p95=float(np.percentile(de, 95)),
                                 de_max=float(de.max()),
                                 share_over_2=float((de > 2.0).mean()),
                                 share_over_5=float((de > 5.0).mean())))
                print(f"gap {scene:10} {family:42} {tag:5} dE {de.mean():6.3f} p95 "
                      f"{np.percentile(de, 95):6.3f} >2 {gaps[-1]['share_over_2'] * 100:5.1f}%",
                      flush=True)

    profiles = []
    for scene in SCENES:
        base = load(BASE / f"{scene}-baseline.tif")
        _, base_c, base_h = linear_to_oklch(srgb_decode(base))
        skin_hue = np.abs((np.degrees(base_h) - SKIN_CENTRE + 180.0) % 360.0 - 180.0) < SKIN_OUTER
        chromatic = base_c > 0.01
        for candidate in CANDIDATES:
            path = FRAMES / f"{scene}-{candidate['id']}-plus.tif"
            if not path.is_file():
                continue
            _, after_c, _ = linear_to_oklch(srgb_decode(load(path)))
            every_rows, every_lean = profile(base_c, after_c, chromatic)
            off_rows, off_lean = profile(base_c, after_c, chromatic & ~skin_hue)
            profiles.append(dict(scene=scene, candidate=candidate["id"],
                                 control=candidate["control"],
                                 every=every_rows, every_lean=every_lean,
                                 off_skin=off_rows, off_skin_lean=off_lean))
            cells = " ".join(f"{r['gain']:.3f}" if r["gain"] is not None else "  -  "
                             for r in off_rows)
            lean = f"{off_lean:.2f}" if off_lean else "  - "
            print(f"{scene:10} {candidate['id']:20} {cells}  off-skin lean {lean}", flush=True)

    (REVIEW / "measurements.json").write_text(
        json.dumps(dict(per_candidate=rows, gaps=gaps, identity=identities), indent=1),
        encoding="utf8")
    (REVIEW / "chroma-profile.json").write_text(json.dumps(profiles, indent=1), encoding="utf8")
    print(f"{len(rows)} candidate renders, {len(gaps)} gaps, {len(profiles)} profiles, "
          f"{len(identities)} identity checks -> {REVIEW}")


def merge():
    """P8-16's rows plus this task's, in one file, so the report's tables come from one source."""
    old = json.loads(P816_MEASURE.read_text(encoding="utf8"))
    new = json.loads((REVIEW / "measurements.json").read_text(encoding="utf8"))
    old_profiles = json.loads(P816_PROFILE.read_text(encoding="utf8"))
    new_profiles = json.loads((REVIEW / "chroma-profile.json").read_text(encoding="utf8"))
    merged = dict(per_candidate=old["per_candidate"] + new["per_candidate"],
                  gaps=old["gaps"] + new["gaps"],
                  identity=new["identity"],
                  long_edge=old["long_edge"],
                  sources=dict(p816="D:/Dev-temp/luminexis/P8-16/review",
                               p829="D:/Dev-temp/luminexis/P8-29/review"))
    (REVIEW / "merged.json").write_text(json.dumps(merged, indent=1), encoding="utf8")
    (REVIEW / "chroma-profile-merged.json").write_text(
        json.dumps(old_profiles + new_profiles, indent=1), encoding="utf8")
    print(f"merged {len(merged['per_candidate'])} rows, {len(merged['gaps'])} gaps, "
          f"{len(old_profiles) + len(new_profiles)} profiles -> {REVIEW / 'merged.json'}")


if __name__ == "__main__":
    (merge if len(sys.argv) > 1 and sys.argv[1] == "merge" else measure)()
