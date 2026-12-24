"""P8-16: the chroma-gain profile, which is what "vibrance leans on low chroma" actually means.

For each candidate at +60, this bins pixels by their OKLCh chroma in the baseline and reports the
median chroma gain in each bin. A vibrance that truly protects already-saturated colour must fall
toward 1.0 as chroma rises; a saturation is flat.

The profile is measured twice: over every chromatic pixel, and over pixels outside the skin hue
window. The second is the honest one for judging the chroma law, because a skin protection is a
hue rule and mixing it into a chroma bin makes the bin's hue mix decide the number.

    PYTHONPATH=C:\\Dev\\ChromaScope\\.venv\\Lib\\site-packages;bench python bench/p816_profile.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_design import SKIN_CENTRE, SKIN_OUTER
from p816_scenes import CANDIDATES, ROOT, SCENES

FRAMES = ROOT / "review" / "frames"
REVIEW = ROOT / "review"
BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def profile(base_c, after_c, mask):
    rows = []
    for lo, hi in BINS:
        band = mask & (base_c >= lo) & (base_c < hi) & (base_c > 1e-4)
        if band.sum() < 500:
            rows.append(dict(lo=lo, hi=hi, share=float(band.mean()), gain=None))
            continue
        gain = float(np.median(after_c[band] / base_c[band]))
        rows.append(dict(lo=lo, hi=hi, share=float(band.mean()), gain=gain))
    filled = [r["gain"] for r in rows if r["gain"] is not None]
    lean = (filled[0] / filled[-1]) if len(filled) >= 2 and filled[-1] > 1e-6 else None
    return rows, lean


def main():
    out = []
    for scene in SCENES:
        base = load(FRAMES / f"{scene}-baseline.tif")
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
            out.append(dict(scene=scene, candidate=candidate["id"], control=candidate["control"],
                            every=every_rows, every_lean=every_lean,
                            off_skin=off_rows, off_skin_lean=off_lean))
            cells = " ".join(f"{r['gain']:.3f}" if r["gain"] is not None else "  -  " for r in off_rows)
            lean = f"{off_lean:.2f}" if off_lean else "  - "
            print(f"{scene:10} {candidate['id']:22} {cells}  off-skin lean {lean}", flush=True)
    (REVIEW / "chroma-profile.json").write_text(json.dumps(out, indent=1), encoding="utf8")
    print(f"\nbins (OKLCh chroma): {' '.join(f'{lo:.2f}-{hi:.2f}' for lo, hi in BINS)}")
    print(f"{len(out)} profiles -> {REVIEW / 'chroma-profile.json'}")


if __name__ == "__main__":
    main()
