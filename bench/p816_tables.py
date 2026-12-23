"""P8-16: print the tables the report quotes, straight from the recorded JSON.

So every number in `docs/design/overlap/vibrance-saturation.md` can be checked without re-running
the 80 renders:

    PYTHONPATH=C:\\Dev\\ChromaScope\\.venv\\Lib\\site-packages;bench python bench/p816_tables.py
    PYTHONPATH=... python bench/p816_tables.py timing
"""
import json
import sys
from pathlib import Path

REVIEW = Path("D:/Dev-temp/luminexis/P8-16/review")
ORDER = ["cbrgb-vibrance", "cbrgb-saturation", "dt-vibrance", "dt-velvia", "dt-colorequal-sat",
         "gc-vibrance", "gc-saturation", "design-a-vibrance", "design-a-saturation",
         "design-b-vibrance", "design-b-saturation"]
SCENES = ("portrait", "landscape", "muted", "saturated")


def measurements():
    return json.loads((REVIEW / "measurements.json").read_text(encoding="utf8"))


def profiles():
    return json.loads((REVIEW / "chroma-profile.json").read_text(encoding="utf8"))


def row(per_candidate, scene, candidate, sign=1):
    return next(r for r in per_candidate if r["scene"] == scene and r["candidate"] == candidate
                and r["sign"] == sign)


def skin_table():
    per_candidate = measurements()["per_candidate"]
    print("skin, portrait +60")
    for c in ORDER:
        r = row(per_candidate, "portrait", c)
        print(f"  {c:22} dE {r['skin_de_mean']:5.2f}  hue {r['skin_hue_deg_mean']:5.3f}  "
              f"p95 {r['skin_hue_deg_p95']:5.3f}")


def clipping_table():
    per_candidate = measurements()["per_candidate"]
    print(f"{'clipping added':22} " + " ".join(f"{s:>10}" for s in SCENES))
    for c in ORDER:
        cells = [f"{row(per_candidate, s, c)['clip_increase'] * 100:6.2f}%" for s in SCENES]
        print(f"{c:22} " + " ".join(f"{x:>10}" for x in cells))


def profile_table():
    data = profiles()
    print("gain profile, off skin, +60 (pale -> rich), lean")
    for c in ORDER:
        for scene in SCENES:
            entry = next((p for p in data if p["scene"] == scene and p["candidate"] == c), None)
            if entry is None:
                continue
            gains = " ".join(f"{b['gain']:.3f}" if b["gain"] is not None else "  -  "
                             for b in entry["off_skin"])
            lean = f"{entry['off_skin_lean']:.2f}" if entry["off_skin_lean"] else " - "
            print(f"  {scene:10} {c:22} {gains}  lean {lean}")


def gap_table():
    gaps = measurements()["gaps"]
    print(f"{'gap (vibrance vs saturation)':32} " + " ".join(f"{s:>10}" for s in SCENES))
    for family in ("darktable color balance RGB", "GreyCard", "design A", "design B"):
        cells = []
        for scene in SCENES:
            g = next((x for x in gaps if x["scene"] == scene and x["family"] == family
                      and x["sign"] == 1), None)
            cells.append(f"{g['de_mean']:6.2f}" if g else "   -  ")
        print(f"{family:32} " + " ".join(f"{x:>10}" for x in cells))


def timing_table():
    rows = json.loads((REVIEW / "timing" / "modules.json").read_text(encoding="utf8"))
    print(f"{'render':40} {'wall':>7} {'module':>8}")
    for r in rows:
        module = {"cbrgb-vibrance": "colorbalancergb", "cbrgb-saturation": "colorbalancergb",
                  "dt-vibrance": "vibrance", "dt-velvia": "velvia",
                  "dt-colorequal": "colorequal"}.get(r["tag"])
        cost = dict(r["modules"]).get(module) if module else None
        print(f"{r['scene'] + ' ' + r['tag']:40} {r['wall']:6.2f}s "
              f"{('%.3f s' % cost) if cost is not None else '-':>8}")


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    if what in ("all", "profiles"):
        profile_table()
        print()
    if what in ("all", "skin"):
        skin_table()
        print()
    if what in ("all", "clip"):
        clipping_table()
        print()
    if what in ("all", "gaps"):
        gap_table()
        print()
    if what in ("all", "timing"):
        timing_table()
