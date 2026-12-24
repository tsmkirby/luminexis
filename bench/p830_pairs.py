"""P8-30: the vibrance-versus-saturation gap, now against Lightroom's own gap.

The owner's complaint was that the two sliders behave nearly the same. The reference supplies the
target: how far apart Lightroom's own two controls are at the same slider position. A candidate
pair is right when its gap is Lightroom's gap - not when it is as large as possible.
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, srgb_decode

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
P816 = Path("D:/Dev-temp/luminexis/P8-16/review/frames")
P829 = Path("D:/Dev-temp/luminexis/P8-29/review/frames")
SCENES = ("portrait", "landscape", "muted", "saturated")

PAIRS = {
    "Lightroom (measured)": (str(REVIEW / "frames/{scene}-lr-vibrance-{tag}.tif"),
                             str(REVIEW / "frames/{scene}-lr-saturation-{tag}.tif")),
    "darktable color balance RGB": (str(P816 / "{scene}-cbrgb-vibrance-{tag}.tif"),
                                    str(P816 / "{scene}-cbrgb-saturation-{tag}.tif")),
    "GreyCard": (str(P816 / "{scene}-gc-vibrance-{tag}.tif"),
                 str(P816 / "{scene}-gc-saturation-{tag}.tif")),
    "design A": (str(P816 / "{scene}-design-a-vibrance-{tag}.tif"),
                 str(P816 / "{scene}-design-a-saturation-{tag}.tif")),
    "design B": (str(P816 / "{scene}-design-b-vibrance-{tag}.tif"),
                 str(P816 / "{scene}-design-b-saturation-{tag}.tif")),
    "ART saturation/vibrance": (str(P829 / "{scene}-art-vibrance-{tag}.tif"),
                                str(P829 / "{scene}-art-saturation-{tag}.tif")),
    "RawTherapee vib vs Exposure sat": (str(P829 / "{scene}-rt-vibrance-{tag}.tif"),
                                        str(P829 / "{scene}-rt-saturation-{tag}.tif")),
    "RawTherapee vib vs Lab chroma": (str(P829 / "{scene}-rt-vibrance-{tag}.tif"),
                                      str(P829 / "{scene}-rt-labchroma-{tag}.tif")),
}


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


rows = []
print("mean dE2000 between a family's own vibrance and its own saturation")
print(f"  {'family':34} " + " ".join(f"{s:>9}" for s in SCENES) + "   mean")
for name, (vib, sat) in PAIRS.items():
    cells = []
    for scene in SCENES:
        a = Path(vib.format(scene=scene, tag="plus"))
        b = Path(sat.format(scene=scene, tag="plus"))
        if not (a.is_file() and b.is_file()):
            cells.append(float("nan"))
            continue
        de = delta_e_2000(linear_to_lab(srgb_decode(load(a))),
                          linear_to_lab(srgb_decode(load(b))))
        cells.append(float(de.mean()))
        rows.append(dict(family=name, scene=scene, de_mean=float(de.mean()),
                         de_p95=float(np.percentile(de, 95)),
                         share_over_2=float((de > 2).mean()),
                         share_over_5=float((de > 5).mean())))
    print(f"  {name:34} " + " ".join(f"{c:9.2f}" for c in cells) + f"   {np.nanmean(cells):5.2f}")

print("\nthe same for the negative direction")
print(f"  {'family':34} " + " ".join(f"{s:>9}" for s in SCENES) + "   mean")
for name, (vib, sat) in PAIRS.items():
    cells = []
    for scene in SCENES:
        a = Path(vib.format(scene=scene, tag="minus"))
        b = Path(sat.format(scene=scene, tag="minus"))
        if not (a.is_file() and b.is_file()):
            cells.append(float("nan"))
            continue
        de = delta_e_2000(linear_to_lab(srgb_decode(load(a))),
                          linear_to_lab(srgb_decode(load(b))))
        cells.append(float(de.mean()))
        rows.append(dict(family=name, scene=scene, sign=-1, de_mean=float(de.mean()),
                         de_p95=float(np.percentile(de, 95)),
                         share_over_2=float((de > 2).mean()),
                         share_over_5=float((de > 5).mean())))
    print(f"  {name:34} " + " ".join(f"{c:9.2f}" for c in cells) + f"   {np.nanmean(cells):5.2f}")

# how close is ART's saturation to Lightroom's, pixel for pixel?
print("\nper-pixel agreement of the two closest saturations with the model")
for scene in SCENES:
    ref = load(REVIEW / "frames" / f"{scene}-lr-saturation-plus.tif")
    for cid, folder, label in (("art-saturation", P829, "ART saturation"),
                               ("art-cc-saturation", P829, "ART colour-correction"),
                               ("rt-labchroma", P829, "RT Lab chroma"),
                               ("gc-saturation", P816, "GreyCard saturation")):
        cand = load(folder / f"{scene}-{cid}-plus.tif")
        de = delta_e_2000(linear_to_lab(srgb_decode(ref)),
                          linear_to_lab(srgb_decode(cand)))
        print(f"  {scene:10} {label:24} max abs {np.abs(ref - cand).max():.2e}  "
              f"dE mean {de.mean():.4f}  p95 {np.percentile(de, 95):.4f}")

(REVIEW / "pairs.json").write_text(json.dumps(dict(rows=rows), indent=1), encoding="utf8")
print(f"\n-> {REVIEW / 'pairs.json'}")
