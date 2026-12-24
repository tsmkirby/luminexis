"""P8-30: re-score every candidate against the Lightroom reference model.

The earlier report ranked candidates by metrics it defined itself (lean, gap, skin, clipping).
This scores them against a reference: the measured Camera Raw 18.7 response from
`p830_lightroom.py`, rendered on the identical four baselines (`bench/p830_render.py`).

The decisive measurement is unchanged in spirit - a vibrance and a saturation differ in how the
chroma gain varies with the colour's existing chroma - but it is now a *distance* rather than a
self-defined threshold:

  gain error      per pixel, |log2(gain_candidate) - log2(gain_reference)| in OKLCh chroma, pooled
                  over a chroma x hue grid (6 chroma bins x 12 hue bins, weighted by pixel share).
                  This is the whole response surface, not one number: a candidate that boosts pale
                  blues but not pale greens is wrong even if its "lean" matches.
  skin excess     the chroma gain the candidate gives skin pixels divided by the gain the reference
                  gives them, at matched chroma. 1.0 = Lightroom's own skin behaviour.
  rich excess     the same ratio in the richest chroma bin - the "protects already-saturated
                  colours" property.
  clip added      newly clipped pixels over the reference's own newly clipped pixels.
  hue vs ref      median |OKLCh hue change| minus the reference's own median, in degrees.

    python bench/p830_score.py            # every table, written to review/scores.json
    python bench/p830_score.py tables     # print the report's tables from the recorded JSON
"""
import json
import sys
from pathlib import Path

import numpy as np
import tifffile

from p816_color import delta_e_2000, linear_to_lab, linear_to_oklch, srgb_decode
from p816_measure import clipped, skin_mask
from p830_lightroom import load_table

P816 = Path("D:/Dev-temp/luminexis/P8-16")
P829 = Path("D:/Dev-temp/luminexis/P8-29")
ROOT = Path("D:/Dev-temp/luminexis/P8-30")
REVIEW = ROOT / "review"
REF_FRAMES = REVIEW / "frames"
BASE = P816 / "review" / "frames"

SCENES = ("portrait", "landscape", "muted", "saturated")
CHROMA_BINS = [(0.00, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.08), (0.08, 0.12), (0.12, 1.00)]
HUE_BINS = 12                     # 30 degree sectors of OKLCh hue
MIN_PIXELS = 300                  # a cell needs this many pixels to be scored

# Every candidate from P8-16 and P8-29, with the folder its renders live in.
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
    ("rt-labchroma", "saturation", P829, "RawTherapee Lab chromaticity"),
    ("art-vibrance", "vibrance", P829, "ART vibrance"),
    ("art-saturation", "saturation", P829, "ART saturation"),
    ("art-cc-saturation", "saturation", P829, "ART colour-correction saturation"),
    ("design-a-vibrance", "vibrance", P816, "design A vibrance"),
    ("design-a-saturation", "saturation", P816, "design A saturation"),
    ("design-b-vibrance", "vibrance", P816, "design B vibrance"),
    ("design-b-saturation", "saturation", P816, "design B saturation"),
]
REFERENCE = {"vibrance": "lr-vibrance", "saturation": "lr-saturation"}


def load(path):
    image = tifffile.imread(path)
    scale = 65535.0 if image.dtype == np.uint16 else 255.0
    return np.ascontiguousarray(image[..., :3], np.float64) / scale


def chroma_hue(encoded):
    lightness, chroma, hue = linear_to_oklch(srgb_decode(encoded))
    return lightness, chroma, np.degrees(hue) % 360.0


def hue_delta(h1, h2):
    return np.abs((h1 - h2 + 180.0) % 360.0 - 180.0)


def response_surface(base_c, base_h, cand_c, ref_c, mask):
    """The chroma x hue grid of the candidate's gain error against the reference."""
    cells = []
    for lo, hi in CHROMA_BINS:
        for sector in range(HUE_BINS):
            hlo = sector * 360.0 / HUE_BINS
            hhi = hlo + 360.0 / HUE_BINS
            band = mask & (base_c >= lo) & (base_c < hi) & (base_c > 1e-4) \
                & (base_h >= hlo) & (base_h < hhi)
            count = int(band.sum())
            if count < MIN_PIXELS:
                continue
            gain_c = cand_c[band] / base_c[band]
            gain_r = ref_c[band] / base_c[band]
            # log2 keeps the error symmetric: half the gain and double the gain are equally wrong
            err = np.log2(np.maximum(gain_c, 1e-3)) - np.log2(np.maximum(gain_r, 1e-3))
            cells.append(dict(chroma_lo=lo, chroma_hi=hi, hue_lo=hlo, count=count,
                              share=count / max(int(mask.sum()), 1),
                              gain_candidate=float(np.median(gain_c)),
                              gain_reference=float(np.median(gain_r)),
                              error=float(np.median(err)),
                              error_abs=float(np.median(np.abs(err)))))
    if not cells:
        return dict(cells=[], rms=None, weighted_mean=None, worst=None, coverage=0.0)
    weights = np.array([c["share"] for c in cells])
    errors = np.array([c["error"] for c in cells])
    rms = float(np.sqrt(np.average(errors ** 2, weights=weights)))
    worst = max(cells, key=lambda c: abs(c["error"]))
    return dict(cells=cells, rms=rms,
                weighted_mean=float(np.average(errors, weights=weights)),
                worst=dict(chroma=(worst["chroma_lo"], worst["chroma_hi"]),
                           hue=worst["hue_lo"], error=worst["error"]),
                coverage=float(weights.sum()))


def band_gain(base_c, cand_c, ref_c, mask):
    if not mask.any():
        return None
    return dict(candidate=float(np.median(cand_c[mask] / base_c[mask])),
                reference=float(np.median(ref_c[mask] / base_c[mask])),
                pixels=int(mask.sum()))


def score_scene(scene, sign):
    tag = "plus" if sign > 0 else "minus"
    base = load(BASE / f"{scene}-baseline.tif")
    base_l, base_c, base_h = chroma_hue(base)
    skin = skin_mask(base)
    chromatic = base_c > 0.01
    off_skin = chromatic & ~skin
    clip_base = clipped(base).any(-1)
    base_lab = linear_to_lab(srgb_decode(base))
    richest = chromatic & (base_c >= 0.12)
    pale = chromatic & (base_c < 0.04)
    rows = []
    for cid, control, folder, label in CANDIDATES:
        path = folder / "review" / "frames" / f"{scene}-{cid}-{tag}.tif"
        if not path.is_file():
            continue
        ref_path = REF_FRAMES / f"{scene}-{REFERENCE[control]}-{tag}.tif"
        if not ref_path.is_file():
            raise FileNotFoundError(ref_path)
        cand = load(path)
        ref = load(ref_path)
        _, cand_c, cand_h = chroma_hue(cand)
        _, ref_c, ref_h = chroma_hue(ref)
        surface = response_surface(base_c, base_h, cand_c, ref_c, off_skin)
        # skin: the same rule as the reference, on ChromaScope's gate
        skin_gain = band_gain(base_c, cand_c, ref_c, skin & chromatic)
        rich_gain = band_gain(base_c, cand_c, ref_c, richest)
        pale_gain = band_gain(base_c, cand_c, ref_c, pale)
        # clipping, against the reference's own
        clip_cand = clipped(cand).any(-1)
        clip_ref = clipped(ref).any(-1)
        hue_cand = hue_delta(base_h, cand_h)
        hue_ref = hue_delta(base_h, ref_h)
        visible = chromatic & (cand_c > 0.005) & (ref_c > 0.005)
        de_ref = delta_e_2000(base_lab, linear_to_lab(srgb_decode(ref)))
        de_cand = delta_e_2000(base_lab, linear_to_lab(srgb_decode(cand)))
        de_between = delta_e_2000(linear_to_lab(srgb_decode(ref)),
                                  linear_to_lab(srgb_decode(cand)))
        rows.append(dict(
            scene=scene, candidate=cid, control=control, label=label, sign=sign,
            gain_error_rms_log2=surface["rms"],
            gain_error_mean_log2=surface["weighted_mean"],
            gain_error_as_ratio=(2.0 ** surface["rms"]) if surface["rms"] is not None else None,
            gain_error_worst=surface["worst"],
            gain_coverage=surface["coverage"],
            cells=surface["cells"],
            skin=skin_gain,
            skin_excess=(skin_gain["candidate"] / skin_gain["reference"]
                         if skin_gain and skin_gain["reference"] > 1e-6 else None),
            richest=rich_gain,
            rich_excess=(rich_gain["candidate"] / rich_gain["reference"]
                         if rich_gain and rich_gain["reference"] > 1e-6 else None),
            pale=pale_gain,
            pale_excess=(pale_gain["candidate"] / pale_gain["reference"]
                         if pale_gain and pale_gain["reference"] > 1e-6 else None),
            clip_added=float((clip_cand & ~clip_base).mean()),
            clip_reference=float((clip_ref & ~clip_base).mean()),
            clip_excess=(float((clip_cand & ~clip_base).mean())
                         / max(float((clip_ref & ~clip_base).mean()), 1e-9)),
            hue_change_median=float(np.median(hue_cand[visible])) if visible.any() else None,
            hue_change_reference=float(np.median(hue_ref[visible])) if visible.any() else None,
            hue_change_p95=float(np.percentile(hue_cand[visible], 95)) if visible.any() else None,
            hue_change_reference_p95=float(np.percentile(hue_ref[visible], 95)) if visible.any() else None,
            de_from_baseline=float(de_cand.mean()),
            de_reference=float(de_ref.mean()),
            de_from_reference=float(de_between.mean()),
            de_from_reference_p95=float(np.percentile(de_between, 95)),
            effect_ratio=float(de_cand.mean() / max(de_ref.mean(), 1e-9)),
        ))
    return rows


def rank(rows):
    """One ordering: the primary metric, averaged over the two colour scenes and both signs."""
    by_candidate = {}
    for row in rows:
        entry = by_candidate.setdefault(row["candidate"], dict(
            candidate=row["candidate"], label=row["label"], control=row["control"],
            rms=[], skin=[], rich=[], clip=[], hue=[], scenes=[]))
        if row["gain_error_rms_log2"] is not None:
            entry["rms"].append(row["gain_error_rms_log2"])
        if row["skin_excess"] is not None:
            entry["skin"].append(row["skin_excess"])
        if row["rich_excess"] is not None:
            entry["rich"].append(row["rich_excess"])
        entry["clip"].append(row["clip_added"])
        if row["hue_change_median"] is not None:
            entry["hue"].append(row["hue_change_median"])
        entry["scenes"].append(row["scene"])
    out = []
    for entry in by_candidate.values():
        out.append(dict(candidate=entry["candidate"], label=entry["label"],
                        control=entry["control"],
                        rms=float(np.mean(entry["rms"])) if entry["rms"] else None,
                        rms_worst=float(np.max(entry["rms"])) if entry["rms"] else None,
                        skin=float(np.mean(entry["skin"])) if entry["skin"] else None,
                        rich=float(np.mean(entry["rich"])) if entry["rich"] else None,
                        clip=float(np.mean(entry["clip"])) if entry["clip"] else None,
                        hue=float(np.mean(entry["hue"])) if entry["hue"] else None,
                        scenes=sorted(set(entry["scenes"]))))
    out.sort(key=lambda r: (r["rms"] is None, r["rms"] if r["rms"] is not None else 0.0))
    return out


def main():
    REVIEW.mkdir(parents=True, exist_ok=True)
    rows = []
    for scene in SCENES:
        for sign in (1, -1):
            scene_rows = score_scene(scene, sign)
            rows += scene_rows
            print(f"{scene:10} {'+' if sign > 0 else '-'}60  {len(scene_rows)} candidates", flush=True)
    # the reference's own behaviour, so the report can state what Lightroom does on these scenes
    reference = []
    for scene in SCENES:
        base = load(BASE / f"{scene}-baseline.tif")
        _, base_c, base_h = chroma_hue(base)
        skin = skin_mask(base)
        chromatic = base_c > 0.01
        clip_base = clipped(base).any(-1)
        for sign, tag in ((1, "plus"), (-1, "minus")):
            for control in ("vibrance", "saturation"):
                ref = load(REF_FRAMES / f"{scene}-{REFERENCE[control]}-{tag}.tif")
                _, ref_c, ref_h = chroma_hue(ref)
                profile = []
                for lo, hi in CHROMA_BINS:
                    band = chromatic & (base_c >= lo) & (base_c < hi) & (base_c > 1e-4)
                    profile.append(dict(lo=lo, hi=hi, share=float(band.mean()),
                                        gain=float(np.median(ref_c[band] / base_c[band]))
                                        if band.sum() >= 300 else None))
                gains = [p["gain"] for p in profile if p["gain"] is not None]
                reference.append(dict(
                    scene=scene, control=control, sign=sign,
                    profile=profile,
                    lean=(gains[0] / gains[-1]) if len(gains) >= 2 and gains[-1] > 1e-6 else None,
                    skin_gain=float(np.median(ref_c[skin & chromatic] / base_c[skin & chromatic])),
                    off_skin_gain=float(np.median(ref_c[chromatic & ~skin] / base_c[chromatic & ~skin])),
                    hue_change_median=float(np.median(hue_delta(base_h, ref_h)[chromatic])),
                    hue_change_p95=float(np.percentile(hue_delta(base_h, ref_h)[chromatic], 95)),
                    clip_added=float((clipped(ref).any(-1) & ~clip_base).mean()),
                    chroma_mean_before=float(base_c.mean()), chroma_mean_after=float(ref_c.mean())))
    ranked = rank(rows)
    payload = dict(rows=rows, ranked=ranked, reference=reference,
                   scenes=list(SCENES), chroma_bins=CHROMA_BINS, hue_bins=HUE_BINS,
                   table_sha256="c5cbe0b72fd5b30c4eadce273ccd741f02b18e226de1d7327e76c7a8ad168804")
    (REVIEW / "scores.json").write_text(json.dumps(payload, indent=1), encoding="utf8")
    print(f"\n{len(rows)} candidate/scene/sign rows -> {REVIEW / 'scores.json'}")
    print("\nranked by gain error against the Lightroom model (log2 RMS over chroma x hue):")
    for i, r in enumerate(ranked, 1):
        print(f"  {i:2}. {r['label']:44} {r['control']:10} "
              f"{'%.3f' % r['rms'] if r['rms'] is not None else '  -  '} "
              f"(x{'%.2f' % (2 ** r['rms']) if r['rms'] is not None else ' -  '}) "
              f"skin {r['skin']:.2f} rich {r['rich']:.2f} clip {r['clip'] * 100:.2f}%")


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "tables":
        from p830_tables import main as tables
        tables()
    else:
        main()
