"""P8-30: independent check of the saturation half of the reference model.

ART's Saturation is a luminance-preserving scale of each channel's deviation from luminance
(`ipsaturation.cc:77-79`, linear Rec.2020). Camera Raw's measured Saturation is a chroma scale
about ProPhoto luminance with a per-channel clamp. The two are the same operator wherever the
clamp does not bind, so a shipped GPL engine agreeing with the model to dE 0.02 on four real
photographs is evidence the model is not an artefact of its own construction.

    python bench/p830_saturation_check.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, srgb_decode
from p816_measure import clipped

REF = Path("D:/Dev-temp/luminexis/P8-30/review/frames")
P829 = Path("D:/Dev-temp/luminexis/P8-29/review/frames")
SCENES = ("portrait", "landscape", "muted", "saturated")


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


rows = []
for scene in SCENES:
    for tag in ("plus", "minus"):
        ref = load(REF / f"{scene}-lr-saturation-{tag}.tif")
        art = load(P829 / f"{scene}-art-saturation-{tag}.tif")
        de = delta_e_2000(linear_to_lab(srgb_decode(ref)), linear_to_lab(srgb_decode(art)))
        clipped_any = clipped(ref).any(-1) | clipped(art).any(-1)
        rows.append(dict(scene=scene, sign=1 if tag == "plus" else -1,
                         de_mean=float(de.mean()), de_p95=float(np.percentile(de, 95)),
                         de_max=float(de.max()),
                         de_mean_ingamut=float(de[~clipped_any].mean()) if (~clipped_any).any() else None,
                         de_max_ingamut=float(de[~clipped_any].max()) if (~clipped_any).any() else None,
                         de_mean_clipped=float(de[clipped_any].mean()) if clipped_any.any() else None,
                         clipped_share=float(clipped_any.mean())))
        print(f"{scene:10} {tag:5}  dE mean {de.mean():.4f}  p95 {np.percentile(de, 95):.4f}  "
              f"max {de.max():.3f}  |  in gamut mean {rows[-1]['de_mean_ingamut']:.4f} "
              f"max {rows[-1]['de_max_ingamut']:.3f}  |  at a rail "
              f"{rows[-1]['clipped_share'] * 100:.1f}% of the frame")

(Path("D:/Dev-temp/luminexis/P8-30/review/saturation-check.json")
 .write_text(json.dumps(dict(rows=rows), indent=1), encoding="utf8"))
print("\n-> review/saturation-check.json")
