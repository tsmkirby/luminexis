"""P8-30: print the analysis tables the report quotes.

    python bench/p830_print.py            # every table
    python bench/p830_print.py rank-plus  # one
"""
import json
import sys
from pathlib import Path

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
SCENES = ("portrait", "landscape", "muted", "saturated")
SAT_EDGES = ["0.06", "0.12", "0.20", "0.32", "0.45", "0.58", "0.70", "0.82", "1.0"]


def analysis():
    return json.loads((REVIEW / "analysis.json").read_text(encoding="utf8"))


def scores():
    return json.loads((REVIEW / "scores.json").read_text(encoding="utf8"))


def rank(sign, control):
    payload = analysis()
    key = f"{control}_{sign}"
    print(f"closeness to the Lightroom model: {control}, {'+60' if sign == 'plus' else '-60'}")
    print(f"  {'candidate':44} {'gain err':>9} {'x':>5} {'excess':>7} {'by sat':>7} "
          f"{'scenes':>7}")
    for entry in payload["ranked"][key]:
        print(f"  {entry['label']:44} {entry['rms']:9.3f} {2 ** entry['rms']:5.2f} "
              f"{entry['excess']:7.3f} {entry['excess_sat']:7.3f} {len(entry['scenes']):7}")


def reference_profiles():
    payload = analysis()
    print("the reference's own gain profile, off skin, binned by ProPhoto HSV saturation")
    print(f"  {'control':11} {'sign':4} {'scene':10} " + " ".join(f"{e:>6}" for e in SAT_EDGES))
    for entry in payload["reference_profiles"]:
        gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -"
                         for p in entry["by_sat"])
        print(f"  {entry['control']:11} {'+60' if entry['sign'] > 0 else '-60':4} "
              f"{entry['scene']:10} {gains}")


def reference_by_value():
    payload = analysis()
    print("the reference's own gain by ProPhoto HSV value (the term no candidate has)")
    print(f"  {'control':11} {'sign':4} {'scene':10} "
          + " ".join(f"{e:>6}" for e in ("0.05", "0.10", "0.16", "0.25", "0.40", "0.60", "0.80", "1.0")))
    for entry in payload["reference_profiles"]:
        gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -"
                         for p in entry["by_value"])
        print(f"  {entry['control']:11} {'+60' if entry['sign'] > 0 else '-60':4} "
              f"{entry['scene']:10} {gains}")


def candidate_profiles(control="vibrance", sign="plus", scenes=("portrait", "landscape")):
    payload = analysis()
    print(f"candidate gain profiles by ProPhoto HSV saturation, {control} {sign}")
    for scene in scenes:
        print(f"  {scene}")
        print(f"    {'candidate':42} " + " ".join(f"{e:>6}" for e in SAT_EDGES))
        ref = next(r for r in payload["reference_profiles"]
                   if r["scene"] == scene and r["control"] == control
                   and (r["sign"] > 0) == (sign == "plus"))
        gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -"
                         for p in ref["by_sat"])
        print(f"    {'LIGHTROOM (measured)':42} {gains}")
        for entry in payload["profiles"]:
            if entry["scene"] != scene or entry["control"] != control:
                continue
            if (entry["sign"] > 0) != (sign == "plus"):
                continue
            gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -"
                             for p in entry["by_sat"])
            print(f"    {entry['candidate']:42} {gains}")


def floors():
    floor = json.loads((REVIEW / "floor.json").read_text(encoding="utf8"))
    print("the reference's own spread inside a chroma x hue cell (the error floor)")
    print(f"  {'scene':10} {'control':11} {'sign':4} {'floor log2':>10} {'x':>5} {'worst cell':>10}")
    for r in floor["rows"]:
        print(f"  {r['scene']:10} {r['control']:11} {'+60' if r['sign'] > 0 else '-60':4} "
              f"{r['floor_log2']:10.3f} {2 ** r['floor_log2']:5.2f} {r['worst_spread']:9.2f}x")


def worst_cells(control="vibrance", sign="plus", scene="portrait"):
    payload = analysis()
    print(f"worst chroma x hue cells: {control} {sign}, {scene}")
    for entry in payload["rows"]:
        if entry["scene"] != scene or entry["control"] != control:
            continue
        if (entry["sign"] > 0) != (sign == "plus"):
            continue
        worst = max(entry["cells"], key=lambda c: abs(c["error"]))
        best = min(entry["cells"], key=lambda c: abs(c["error"]))
        print(f"  {entry['label']:42} worst c{worst['lo']:.2f} h{worst['hue_lo']:3.0f} "
              f"{worst['error']:+.2f} ({2 ** worst['error']:.2f}x)   "
              f"best c{best['lo']:.2f} h{best['hue_lo']:3.0f} {best['error']:+.2f}")


def dE():
    payload = scores()
    print("mean dE2000 from the Lightroom reference at +60")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    ranked = sorted({r["candidate"]: r["label"] for r in payload["rows"]}.items(),
                    key=lambda kv: -np.mean([r["de_from_reference"] for r in payload["rows"]
                                             if r["candidate"] == kv[0] and r["sign"] == 1]))
    for cid, label in ranked:
        cells = []
        for scene in SCENES:
            r = next((x for x in payload["rows"] if x["scene"] == scene
                      and x["candidate"] == cid and x["sign"] == 1), None)
            cells.append(f"{r['de_from_reference']:10.2f}" if r else "         -")
        print(f"  {label:44} " + " ".join(cells))


if __name__ == "__main__":
    import numpy as np
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    sections = {
        "floors": floors,
        "refsat": reference_profiles,
        "refval": reference_by_value,
        "rank-plus-vib": lambda: rank("plus", "vibrance"),
        "rank-minus-vib": lambda: rank("minus", "vibrance"),
        "rank-plus-sat": lambda: rank("plus", "saturation"),
        "rank-minus-sat": lambda: rank("minus", "saturation"),
        "prof-vib": lambda: candidate_profiles("vibrance", "plus"),
        "prof-sat": lambda: candidate_profiles("saturation", "plus"),
        "worst": worst_cells,
        "de": dE,
    }
    for name, fn in sections.items():
        if what in ("all", name):
            fn()
            print()
