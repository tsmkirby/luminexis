"""P8-16 measurement: what each candidate actually does to the four scenes.

For every candidate and scene, against the shared darktable baseline:

  effect        mean / p95 / max dE2000 from the baseline (how much the control moves the picture)
  vibrance gap  mean / p95 dE2000 between that engine's vibrance +60 and saturation +60
                (the owner's complaint: today the two behave nearly the same)
  skin          mean |hue change| in OKLCh degrees and mean dE2000 over ChromaScope's skin gate,
                plus the share of skin pixels whose chroma moved more than 2 %
  gamut         pixels with a channel clipped at 0 or 1, before and after, and the increase
  low-chroma    chroma gain (after / before) for low-chroma pixels (C < 0.06) against
                high-chroma pixels (C > 0.20): the defining property of vibrance

Run with a Python that has numpy + tifffile:
    PYTHONPATH=C:\\Dev\\ChromaScope\\.venv\\Lib\\site-packages;bench python bench/p816_measure.py
"""
import json
from pathlib import Path

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, linear_to_oklch, srgb_decode
from p816_design import hsv_hue
from p816_scenes import CANDIDATES, LONG_EDGE, ROOT, SCENES

FRAMES = ROOT / "review" / "frames"
REVIEW = ROOT / "review"

SKIN_SAT = (0.10, 0.75)
SKIN_VAL = (0.20, 0.98)


def load(path):
    image = tifffile.imread(path)
    if image.dtype == np.uint16:
        image = image.astype(np.float64) / 65535.0
    elif image.dtype == np.uint8:
        image = image.astype(np.float64) / 255.0
    return np.ascontiguousarray(image[..., :3], np.float64)


def skin_mask(encoded):
    """ChromaScope's skin-candidate gate, chromascope/analysis/skin.py:55-56."""
    hue, sat, val = hsv_hue(encoded)
    return ((hue <= 50.0) | (hue >= 345.0)) & (sat >= SKIN_SAT[0]) & (sat <= SKIN_SAT[1]) \
        & (val >= SKIN_VAL[0]) & (val <= SKIN_VAL[1])


def clipped(encoded):
    """A channel at the top or bottom rail of the 16-bit encoding.

    The tolerance is 5e-4, i.e. 33 code values: twice GreyCard's measured pass-through noise (max abs
    2.4e-4 on the portrait baseline), so a round trip cannot move a pixel across the boundary and
    distort the count, while still unambiguously meaning "this channel has hit the rail". The same
    tolerance is used for the baseline and the candidate, and what the report quotes is
    `clip_increase` - pixels clipped in the candidate but not the baseline - which is immune to the
    absolute level a tolerance happens to sit at.
    """
    return (encoded >= 1.0 - 5e-4) | (encoded <= 5e-4)


def hue_degrees(lab):
    return np.degrees(np.arctan2(lab[..., 2], lab[..., 1]))


def hue_difference(h1, h2):
    return np.abs((h1 - h2 + 180.0) % 360.0 - 180.0)


def summarise(base_encoded, after_encoded):
    base_lab = linear_to_lab(srgb_decode(base_encoded))
    after_lab = linear_to_lab(srgb_decode(after_encoded))
    base_l, base_c, _ = linear_to_oklch(srgb_decode(base_encoded))
    after_l, after_c, _ = linear_to_oklch(srgb_decode(after_encoded))
    de = delta_e_2000(base_lab, after_lab)
    skin = skin_mask(base_encoded)
    clip_base = clipped(base_encoded).any(-1)
    clip_after = clipped(after_encoded).any(-1)
    gain = np.divide(after_c, base_c, out=np.ones_like(base_c), where=base_c > 1e-4)
    hue_shift = hue_difference(hue_degrees(base_lab), hue_degrees(after_lab))
    chromatic = base_c > 0.01
    # "Low" and "high" chroma are relative to the frame's own chromatic pixels, because
    # darktable's default pipeline (with sigmoid) compresses chroma far below the camera
    # preview's range: no pixel in any of these four frames reaches OKLCh chroma 0.20.
    pool = base_c[chromatic]
    low_cut = float(np.percentile(pool, 25)) if pool.size else float("nan")
    high_cut = float(np.percentile(pool, 90)) if pool.size else float("nan")
    low = chromatic & (base_c <= low_cut)
    high = chromatic & (base_c >= high_cut)

    def med(values):
        return float(np.median(values)) if values.size else float("nan")

    return {
        "de_mean": float(de.mean()),
        "de_p95": float(np.percentile(de, 95)),
        "de_max": float(de.max()),
        "skin_pixels": int(skin.sum()),
        "skin_share": float(skin.mean()),
        "skin_de_mean": med(de[skin]) if skin.any() else float("nan"),
        "skin_hue_deg_mean": med(hue_shift[skin & chromatic]) if (skin & chromatic).any() else float("nan"),
        "skin_hue_deg_p95": float(np.percentile(hue_shift[skin & chromatic], 95))
        if (skin & chromatic).any() else float("nan"),
        "skin_chroma_moved": float((np.abs(gain[skin] - 1.0) > 0.02).mean()) if skin.any() else float("nan"),
        "clip_before": float(clip_base.mean()),
        "clip_after": float(clip_after.mean()),
        "clip_increase": float((clip_after & ~clip_base).mean()),
        "low_chroma_gain": med(gain[low]) if low.any() else float("nan"),
        "high_chroma_gain": med(gain[high]) if high.any() else float("nan"),
        "low_cut": low_cut,
        "high_cut": high_cut,
        "low_chroma_share": float(low.mean()),
        "high_chroma_share": float(high.mean()),
        "gain_ratio": (med(gain[low]) / med(gain[high]))
        if low.any() and high.any() and med(gain[high]) > 1e-6 else float("nan"),
        "chroma_mean_before": float(base_c.mean()),
        "chroma_mean_after": float(after_c.mean()),
    }


def main():
    rows = []
    for scene in SCENES:
        base = load(FRAMES / f"{scene}-baseline.tif")
        for candidate in CANDIDATES:
            signs = (1, -1) if candidate["symmetric"] else (1,)
            for sign in signs:
                tag = "plus" if sign > 0 else "minus"
                path = FRAMES / f"{scene}-{candidate['id']}-{tag}.tif"
                if not path.is_file():
                    print(f"missing {path.name}")
                    continue
                after = load(path)
                row = dict(scene=scene, candidate=candidate["id"], control=candidate["control"],
                           sign=sign, label=candidate["label"], cite=candidate["cite"],
                           **summarise(base, after))
                rows.append(row)
                print(f"{scene:10} {candidate['id']:22} {tag:5} dE {row['de_mean']:6.2f} "
                      f"skin dE {row['skin_de_mean']:5.2f} hue {row['skin_hue_deg_mean']:4.2f} "
                      f"clip+{row['clip_increase'] * 100:5.2f}% "
                      f"lowgain {row['low_chroma_gain']:.3f} highgain {row['high_chroma_gain']:.3f} "
                      f"ratio {row['gain_ratio']:.2f}", flush=True)

    # the vibrance-versus-saturation gap, per engine family and scene
    gaps = []
    families = {"darktable color balance RGB": ("cbrgb-vibrance", "cbrgb-saturation"),
                "GreyCard": ("gc-vibrance", "gc-saturation"),
                "design A": ("design-a-vibrance", "design-a-saturation"),
                "design B": ("design-b-vibrance", "design-b-saturation")}
    for scene in SCENES:
        for family, (vib, sat) in families.items():
            for sign, tag in ((1, "plus"), (-1, "minus")):
                a = FRAMES / f"{scene}-{vib}-{tag}.tif"
                b = FRAMES / f"{scene}-{sat}-{tag}.tif"
                if not (a.is_file() and b.is_file()):
                    continue
                la = linear_to_lab(srgb_decode(load(a)))
                lb = linear_to_lab(srgb_decode(load(b)))
                de = delta_e_2000(la, lb)
                gaps.append(dict(scene=scene, family=family, sign=sign,
                                 de_mean=float(de.mean()), de_p95=float(np.percentile(de, 95)),
                                 de_max=float(de.max()),
                                 share_over_2=float((de > 2.0).mean()),
                                 share_over_5=float((de > 5.0).mean())))
                print(f"gap {scene:10} {family:26} {tag:5} dE {de.mean():6.3f} p95 "
                      f"{np.percentile(de, 95):6.3f} >2 {gaps[-1]['share_over_2'] * 100:5.1f}%",
                      flush=True)

    (REVIEW / "measurements.json").write_text(
        json.dumps(dict(per_candidate=rows, gaps=gaps, long_edge=LONG_EDGE), indent=1), encoding="utf8")
    print(f"{len(rows)} candidate renders, {len(gaps)} gaps -> {REVIEW / 'measurements.json'}")


if __name__ == "__main__":
    main()
