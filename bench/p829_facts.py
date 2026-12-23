"""P8-29 supporting numbers: the facts the report needs that the P8-16 metrics do not emit.

  floor        the share of each scene below RawTherapee's Lab-chroma floor (C > 6), which is why
               its vibrance leaves the palest bin exactly at gain 1.000
  equivalence  dE2000 between pairs of candidates that the source says are the same law
               (ART's Saturation/Vibrance saturation vs Colour Correction in-saturation), and
               between RawTherapee's vibrance with and without skin protection
  identity     what each engine does to an untouched 16-bit TIFF: the noise floor of every
               measurement in this task

    python bench/p829_facts.py
"""
import json

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, srgb_decode
from p829_rt_art import FRAMES, P816, REVIEW, SCENES

BASE = P816 / "review" / "frames"

PAIRS = [
    ("art-saturation", "art-cc-saturation",
     "ART Saturation/Vibrance saturation vs Colour Correction in-saturation (YUV)"),
    ("rt-vibrance", "rt-vibrance-noskin",
     "RawTherapee Vibrance with skin protection on vs off"),
    ("rt-vibrance", "rt-labchroma",
     "RawTherapee Vibrance vs Lab chromaticity"),
]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def lab_chroma(encoded):
    lab = linear_to_lab(srgb_decode(encoded))
    return np.hypot(lab[..., 1], lab[..., 2])


def main():
    facts = {"floor": [], "equivalence": []}
    for scene in SCENES:
        base = load(BASE / f"{scene}-baseline.tif")
        chroma = lab_chroma(base)
        for threshold in (3.0, 6.0, 10.0):
            facts["floor"].append(dict(scene=scene, lab_chroma=threshold,
                                       share_below=float((chroma <= threshold).mean())))
        for a, b, label in PAIRS:
            for sign, tag in ((1, "plus"), (-1, "minus")):
                pa, pb = FRAMES / f"{scene}-{a}-{tag}.tif", FRAMES / f"{scene}-{b}-{tag}.tif"
                if not (pa.is_file() and pb.is_file()):
                    continue
                de = delta_e_2000(linear_to_lab(srgb_decode(load(pa))),
                                  linear_to_lab(srgb_decode(load(pb))))
                row = dict(scene=scene, a=a, b=b, label=label, sign=sign,
                           de_mean=float(de.mean()), de_p95=float(np.percentile(de, 95)),
                           de_max=float(de.max()), share_over_1=float((de > 1.0).mean()))
                facts["equivalence"].append(row)
                print(f"{scene:10} {a:18} vs {b:20} {tag:5} dE {de.mean():7.4f} "
                      f"p95 {np.percentile(de, 95):7.4f} max {de.max():7.4f} "
                      f">1 {row['share_over_1'] * 100:5.2f}%", flush=True)

    measured = json.loads((REVIEW / "measurements.json").read_text(encoding="utf8"))
    facts["identity"] = measured["identity"]
    (REVIEW / "facts.json").write_text(json.dumps(facts, indent=1), encoding="utf8")

    print("\nLab chroma floor (share of the frame at or below):")
    for scene in SCENES:
        cells = [f["share_below"] for f in facts["floor"] if f["scene"] == scene]
        print(f"  {scene:10} C<=3 {cells[0] * 100:5.1f}%  C<=6 {cells[1] * 100:5.1f}%  "
              f"C<=10 {cells[2] * 100:5.1f}%")
    print("\nidentity (pass-through of an untouched 16-bit TIFF):")
    for row in facts["identity"]:
        print(f"  {row['scene']:10} {row['engine']:3} max abs {row['max_abs']:.2e}  "
              f"dE mean {row['de_mean']:.4f}  p95 {row['de_p95']:.4f}  "
              f"clip+ {row['clip_increase'] * 100:.4f}%")


if __name__ == "__main__":
    main()
