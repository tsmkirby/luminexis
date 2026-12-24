"""P8-30: print every number the report quotes, from the recorded JSON.

    python bench/p830_tables.py            # all sections
    python bench/p830_tables.py rank       # one section

Sources:
    review/curves.json   the measured Camera Raw 18.7 response, decoded from raw_vibrance.bin
    review/scores.json   every candidate's distance from the reference on the four scenes
"""
import json
import sys
from pathlib import Path

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
SCENES = ("portrait", "landscape", "muted", "saturated")
SHORT = {
    "cbrgb-vibrance": "darktable cbrgb vibrance",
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
    "design-b-saturation": "design B saturation",
}
SATURATIONS = [0.06, 0.12, 0.20, 0.32, 0.45, 0.58, 0.70, 0.82]


def curves():
    return json.loads((REVIEW / "curves.json").read_text(encoding="utf8"))


def scores():
    return json.loads((REVIEW / "scores.json").read_text(encoding="utf8"))


def row(payload, scene, candidate, sign=1):
    return next((r for r in payload["rows"]
                 if r["scene"] == scene and r["candidate"] == candidate and r["sign"] == sign), None)


def curve_tables():
    """The reference's own measured response: the chroma law and the skin window."""
    data = curves()
    print("Lightroom Vibrance: measured saturation factor s'/s, hue 60 deg, value 0.16")
    print("  slider  " + " ".join(f"{s:5.2f}" for s in SATURATIONS))
    for entry in data["positive"] + data["negative"]:
        row_ = next(r for r in entry["hue60"]["rows"] if r["value"] == 0.16)
        print(f"  {entry['amount']:+.2f}   " + " ".join(f"{f[0]:5.3f}" for f in row_["factors"]))
    print("\nthe same at hue 30 deg (skin side of the window)")
    for entry in data["positive"] + data["negative"]:
        row_ = next(r for r in entry["hue30"]["rows"] if r["value"] == 0.16)
        print(f"  {entry['amount']:+.2f}   " + " ".join(f"{f[0]:5.3f}" for f in row_["factors"]))

    print("\nLightroom Vibrance: the skin window, +60 and -60 (S=0.12, V=0.16)")
    plus = data["hue_window"]["plus"]["factor"]
    minus = data["hue_window"]["minus"]["factor"]
    for h in range(0, 360, 10):
        print(f"  {h:3d}deg  +60 {plus[h]:.3f}  -60 {minus[h]:.3f}")

    print("\nLightroom Vibrance: the same window as a share of the plateau (+60)")
    plateau = float(sum(plus[60:300]) / len(plus[60:300]))
    for h in (0, 10, 20, 25, 30, 35, 40, 45, 50, 55, 60, 310, 320, 330, 340, 350):
        print(f"  {h:3d}deg  gain {(plus[h] - 1.0):.4f}  = {(plus[h] - 1.0) / (plateau - 1.0) * 100:5.1f}% "
              f"of the plateau")


def rank_table():
    payload = scores()
    print("distance from the Lightroom reference, +60 and -60, all four scenes")
    print(f"  {'candidate':44} {'ctl':5} {'gain err':>9} {'x':>5} {'worst scene':>12} "
          f"{'skin':>5} {'rich':>5} {'clip%':>6} {'hue deg':>8}")
    for entry in payload["ranked"]:
        rms = entry["rms"]
        print(f"  {entry['label']:44} {entry['control'][:4]:5} "
              f"{rms:9.3f} {2 ** rms:5.2f} {entry['rms_worst']:12.3f} "
              f"{entry['skin']:5.2f} {entry['rich']:5.2f} {entry['clip'] * 100:6.2f} "
              f"{entry['hue']:8.2f}")


def per_scene_table():
    payload = scores()
    print("gain error (log2 RMS) by scene, +60")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['gain_error_rms_log2']:10.3f}" if r and r["gain_error_rms_log2"] is not None
                         else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))


def skin_table():
    payload = scores()
    print("skin, portrait, gain given to skin pixels divided by the reference's own")
    print(f"  {'candidate':44} {'+60':>7} {'-60':>7}  {'ref +60':>8} {'ref -60':>8}")
    for entry in payload["ranked"]:
        plus = row(payload, "portrait", entry["candidate"], 1)
        minus = row(payload, "portrait", entry["candidate"], -1)
        if plus is None:
            continue
        print(f"  {entry['label']:44} {plus['skin_excess']:7.2f} "
              f"{minus['skin_excess'] if minus and minus['skin_excess'] else float('nan'):7.2f}  "
              f"{plus['skin']['reference']:8.3f} "
              f"{minus['skin']['reference'] if minus and minus['skin'] else float('nan'):8.3f}")


def rich_table():
    payload = scores()
    print("already-saturated colours (OKLCh chroma >= 0.12): candidate gain / reference gain")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['rich_excess']:10.2f}" if r and r["rich_excess"] is not None
                         else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))


def clip_table():
    payload = scores()
    print("newly clipped, share of frame, +60 (reference in the last row)")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['clip_added'] * 100:9.2f}%" if r else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))
    refs = [x for x in payload["reference"] if x["sign"] > 0]
    for control in ("vibrance", "saturation"):
        cells = [f"{next(x for x in refs if x['scene'] == s and x['control'] == control)['clip_added'] * 100:9.2f}%"
                 for s in SCENES]
        print(f"  {'Lightroom ' + control:44} " + " ".join(cells))


def hue_table():
    payload = scores()
    print("median |OKLCh hue change| at +60, degrees (the reference's own in the last rows)")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['hue_change_median']:10.2f}" if r and r["hue_change_median"] is not None
                         else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))
    refs = [x for x in payload["reference"] if x["sign"] > 0]
    for control in ("vibrance", "saturation"):
        cells = [f"{next(x for x in refs if x['scene'] == s and x['control'] == control)['hue_change_median']:10.2f}"
                 for s in SCENES]
        print(f"  {'Lightroom ' + control:44} " + " ".join(cells))


def reference_table():
    payload = scores()
    print("what the reference itself does on the four scenes: chroma-gain profile, pale -> rich")
    print(f"  {'control':11} {'sign':4} {'scene':10} " +
          " ".join(f"{lo:.2f}-{hi:.2f}" for lo, hi in
                   [(0, .02), (.02, .04), (.04, .06), (.06, .08), (.08, .12), (.12, 1)]))
    for entry in payload["reference"]:
        gains = " ".join(f"{p['gain']:10.3f}" if p["gain"] is not None else "         -"
                         for p in entry["profile"])
        print(f"  {entry['control']:11} {'+60' if entry['sign'] > 0 else '-60':4} "
              f"{entry['scene']:10} {gains}  lean "
              f"{entry['lean']:.2f}" if entry["lean"] else "")


def reference_summary():
    payload = scores()
    print("the reference's own summary numbers")
    print(f"  {'control':11} {'sign':4} {'scene':10} {'lean':>5} {'skin gain':>10} "
          f"{'off-skin':>9} {'hue med':>8} {'hue p95':>8} {'clip+':>7}")
    for entry in payload["reference"]:
        print(f"  {entry['control']:11} {'+60' if entry['sign'] > 0 else '-60':4} {entry['scene']:10} "
              f"{entry['lean']:5.2f} {entry['skin_gain']:10.3f} {entry['off_skin_gain']:9.3f} "
              f"{entry['hue_change_median']:8.2f} {entry['hue_change_p95']:8.2f} "
              f"{entry['clip_added'] * 100:6.2f}%")


def de_table():
    payload = scores()
    print("mean dE2000 between each candidate and the Lightroom reference, +60")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['de_from_reference']:10.2f}" if r else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))


def effect_table():
    payload = scores()
    print("how much each control moves the picture, relative to the reference (mean dE2000 ratio)")
    print(f"  {'candidate':44} " + " ".join(f"{s:>10}" for s in SCENES))
    for entry in payload["ranked"]:
        cells = []
        for scene in SCENES:
            r = row(payload, scene, entry["candidate"])
            cells.append(f"{r['effect_ratio']:10.2f}" if r else "         -")
        print(f"  {entry['label']:44} " + " ".join(cells))


def worst_table():
    payload = scores()
    print("the single worst chroma x hue cell, +60, portrait and landscape")
    for scene in ("portrait", "landscape"):
        print(f"  {scene}")
        for entry in payload["ranked"]:
            r = row(payload, scene, entry["candidate"])
            if not r or not r["gain_error_worst"]:
                continue
            w = r["gain_error_worst"]
            print(f"    {entry['label']:42} chroma {w['chroma'][0]:.2f}-{w['chroma'][1]:.2f} "
                  f"hue {w['hue']:5.0f}deg  error {w['error']:+.2f} log2 "
                  f"(x{2 ** w['error']:.2f})")


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    sections = dict(curves=curve_tables, rank=rank_table, scene=per_scene_table, skin=skin_table,
                    rich=rich_table, clip=clip_table, hue=hue_table, ref=reference_table,
                    refsum=reference_summary, de=de_table, effect=effect_table, worst=worst_table)
    for name, fn in sections.items():
        if what in ("all", name):
            fn()
            print()
