"""P8-29: print every number the report quotes, from the recorded JSON.

    python bench/p829_tables.py            # all tables
    python bench/p829_tables.py profiles   # one section

Sources, all written by the other scripts in this task:
    review/measurements.json        per-candidate rows and the vibrance-vs-saturation gaps
    review/chroma-profile.json      the off-skin chroma-gain profiles
    review/facts.json               Lab-chroma floor, candidate equivalences, identity noise floor
    review/timing/wall.json         median-of-five wall time per operator
"""
import json
import sys
from pathlib import Path

REVIEW = Path("D:/Dev-temp/luminexis/P8-29/review")
SCENES = ("portrait", "landscape", "muted", "saturated")

# P8-16's rows first, then this task's, so a table reads as one ranked list.
ORDER = ["cbrgb-vibrance", "cbrgb-saturation", "dt-vibrance", "dt-velvia", "dt-colorequal-sat",
         "gc-vibrance", "gc-saturation", "rt-vibrance", "rt-vibrance-noskin", "rt-vibrance-pastel",
         "rt-saturation", "rt-labchroma", "art-vibrance", "art-saturation", "art-cc-saturation",
         "design-a-vibrance", "design-a-saturation", "design-b-vibrance", "design-b-saturation"]
NEW = ORDER[7:15]
SHORT = {"cbrgb-vibrance": "darktable cbrgb vibrance",
         "cbrgb-saturation": "darktable cbrgb saturation",
         "dt-vibrance": "darktable vibrance (deprecated)",
         "dt-velvia": "darktable velvia",
         "dt-colorequal-sat": "darktable colour equalizer",
         "gc-vibrance": "GreyCard vibrance",
         "gc-saturation": "GreyCard saturation",
         "rt-vibrance": "RawTherapee vibrance",
         "rt-vibrance-noskin": "RawTherapee vibrance, no skin",
         "rt-vibrance-pastel": "RawTherapee vibrance, pastels only",
         "rt-saturation": "RawTherapee Exposure saturation",
         "rt-labchroma": "RawTherapee Lab chromaticity",
         "art-vibrance": "ART vibrance",
         "art-saturation": "ART saturation",
         "art-cc-saturation": "ART colour-correction saturation",
         "design-a-vibrance": "design A vibrance",
         "design-a-saturation": "design A saturation",
         "design-b-vibrance": "design B vibrance",
         "design-b-saturation": "design B saturation"}


def merged():
    return json.loads((REVIEW / "merged.json").read_text(encoding="utf8"))


def profiles():
    return json.loads((REVIEW / "chroma-profile-merged.json").read_text(encoding="utf8"))


def facts():
    return json.loads((REVIEW / "facts.json").read_text(encoding="utf8"))


def row(per_candidate, scene, candidate, sign=1):
    return next((r for r in per_candidate
                 if r["scene"] == scene and r["candidate"] == candidate and r["sign"] == sign), None)


def profile_rows():
    print("gain profile, off skin, +60, pale -> rich (OKLCh chroma bins 0-0.02 ... 0.12+), lean")
    print(f"  {'candidate':34} {'scene':10} " + " ".join(f"{b:>6}" for b in
                                                          ("0.02", "0.04", "0.06", "0.08", "0.12", "1.0"))
          + "   lean")
    for candidate in ORDER:
        for scene in SCENES:
            entry = next((p for p in profiles()
                          if p["scene"] == scene and p["candidate"] == candidate), None)
            if entry is None:
                continue
            gains = " ".join(f"{b['gain']:6.3f}" if b["gain"] is not None else "     -"
                             for b in entry["off_skin"])
            lean = f"{entry['off_skin_lean']:5.2f}" if entry["off_skin_lean"] else "    -"
            print(f"  {SHORT[candidate]:34} {scene:10} {gains}   {lean}")


def skin_table():
    per_candidate = merged()["per_candidate"]
    print("skin, portrait +60 (ChromaScope gate)")
    for candidate in ORDER:
        r = row(per_candidate, "portrait", candidate)
        if r is None:
            continue
        print(f"  {SHORT[candidate]:34} dE {r['skin_de_mean']:5.2f}  hue {r['skin_hue_deg_mean']:5.3f}"
              f"  p95 {r['skin_hue_deg_p95']:5.3f}  share {r['skin_share'] * 100:4.1f}%")


def clipping_table():
    per_candidate = merged()["per_candidate"]
    print(f"newly clipped, share of frame at +60")
    print(f"  {'candidate':34} " + " ".join(f"{s:>10}" for s in SCENES))
    for candidate in ORDER:
        cells = []
        for scene in SCENES:
            r = row(per_candidate, scene, candidate)
            cells.append(f"{r['clip_increase'] * 100:6.2f}%" if r else "    -  ")
        print(f"  {SHORT[candidate]:34} " + " ".join(f"{x:>10}" for x in cells))


def gap_table():
    gaps = merged()["gaps"]
    families = ("darktable color balance RGB", "GreyCard", "RawTherapee Vibrance vs Exposure saturation",
                "RawTherapee Vibrance vs Lab chromaticity", "ART Saturation/Vibrance",
                "design A", "design B")
    print("mean dE2000 between a family's own vibrance +60 and its own saturation +60")
    print(f"  {'family':44} " + " ".join(f"{s:>8}" for s in SCENES))
    for family in families:
        cells = []
        for scene in SCENES:
            g = next((x for x in gaps if x["scene"] == scene and x["family"] == family
                      and x["sign"] == 1), None)
            cells.append(f"{g['de_mean']:8.2f}" if g else "     -  ")
        print(f"  {family:44} " + " ".join(cells))


def effect_table():
    per_candidate = merged()["per_candidate"]
    print("effect at +60: mean dE2000 from the baseline, and the low/high chroma gain ratio")
    print(f"  {'candidate':34} " + " ".join(f"{s:>16}" for s in SCENES))
    for candidate in ORDER:
        cells = []
        for scene in SCENES:
            r = row(per_candidate, scene, candidate)
            cells.append(f"{r['de_mean']:6.2f}/{r['gain_ratio']:5.2f}" if r else "     -  ")
        print(f"  {SHORT[candidate]:34} " + " ".join(f"{x:>16}" for x in cells))


def identity_table():
    print("identity: an untouched 16-bit TIFF through each engine (the measurement noise floor)")
    for r in facts()["identity"]:
        print(f"  {r['scene']:10} {r['engine']:3} max abs {r['max_abs']:.2e}  dE mean {r['de_mean']:.4f}"
              f"  p95 {r['de_p95']:.4f}  clip+ {r['clip_increase'] * 100:.4f}%")


def floor_table():
    print("Lab chroma floor (RawTherapee's vibrance does nothing below C=6)")
    for scene in SCENES:
        cells = [f for f in facts()["floor"] if f["scene"] == scene]
        print(f"  {scene:10} C<=3 {cells[0]['share_below'] * 100:5.1f}%  "
              f"C<=6 {cells[1]['share_below'] * 100:5.1f}%  C<=10 {cells[2]['share_below'] * 100:5.1f}%")


def equivalence_table():
    print("candidate pairs the source says are the same law, measured")
    for r in facts()["equivalence"]:
        if r["sign"] < 0:
            continue
        print(f"  {r['scene']:10} {SHORT.get(r['a'], r['a']):30} vs {SHORT.get(r['b'], r['b']):32} "
              f"dE {r['de_mean']:7.4f} p95 {r['de_p95']:7.4f} >1 {r['share_over_1'] * 100:5.2f}%")


def speed_table():
    rows = json.loads((REVIEW / "timing" / "wall.json").read_text(encoding="utf8"))
    print("wall time, median of 5, 1600 px 16-bit TIFF round trip (delta is against identity)")
    print(f"  {'scene':10} {'engine':6} {'operator':26} {'median':>8} {'delta':>8}")
    for r in rows:
        delta = f"{r['delta']:+.3f}s" if "delta" in r else "-"
        print(f"  {r['scene']:10} {r['engine']:6} {SHORT.get(r['candidate'], r['candidate']):26} "
              f"{r['median']:7.3f}s {delta:>8}")


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    sections = dict(profiles=profile_rows, skin=skin_table, clip=clipping_table, gaps=gap_table,
                    effect=effect_table, identity=identity_table, floor=floor_table,
                    equivalence=equivalence_table, speed=speed_table)
    for name, fn in sections.items():
        if what in ("all", name):
            fn()
            print()
