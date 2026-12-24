"""P8-16: choose the portrait by measured skin share after the default pipeline.

The scout measured the embedded camera preview; this measures the frame the candidates actually
see. ChromaScope's candidate gate is reused verbatim (`chromascope/analysis/skin.py:55-56`).
"""
import numpy as np
import tifffile

from p816_design import hsv_hue
from p816_scenes import ROOT

OUT = ROOT / "probe" / "chroma"
NAMES = ["p40-family", "r6-terracotta", "gfx-porch", "r5mk2-tomato", "x100-arches",
         "z9-sculpture", "j2-blocks", "zve10-lantern", "nx1-sky", "gr-paint", "e10-mint"]


def main():
    for name in NAMES:
        path = OUT / f"{name}.tif"
        if not path.is_file():
            continue
        image = tifffile.imread(path).astype(np.float64) / 65535.0
        hue, sat, val = hsv_hue(image[..., :3])
        skin = ((hue <= 50.0) | (hue >= 345.0)) & (sat >= 0.10) & (sat <= 0.75) \
            & (val >= 0.20) & (val <= 0.98)
        # a skin-tone hue band is not enough on its own; report the mean saturation inside it too,
        # because skin is the only common subject with both that hue and a mid saturation
        print(f"{name:16} skin share {skin.mean() * 100:5.1f}%  mean S {sat[skin].mean():.3f} "
              f" mean V {val[skin].mean():.3f}")


if __name__ == "__main__":
    main()
