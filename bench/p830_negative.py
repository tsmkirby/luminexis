"""P8-30: the negative direction, which the earlier report never scored.

Lightroom's negative Vibrance takes the *palest* colours down hardest (measured: gain 0.349 at
ProPhoto HSV S=0.06 rising to 0.494 at S=1.0 on the portrait) - it is the mirror of the positive
law, not a plain desaturation. A design whose vibrance has a `room` factor pointing the other way
will therefore be wrong at -60 even when it is right at +60. This prints every candidate's
negative profile beside the reference's.

    python bench/p830_negative.py
"""
import json
from pathlib import Path

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")
EDGES = ["0.06", "0.12", "0.20", "0.32", "0.45", "0.58", "0.70", "0.82", "1.0"]


def analysis():
    return json.loads((REVIEW / "analysis.json").read_text(encoding="utf8"))


payload = analysis()
for scene in ("portrait", "landscape"):
    print(f"{scene}: gain profile at -60, binned by ProPhoto HSV saturation (off skin)")
    print(f"  {'candidate':42} " + " ".join(f"{e:>6}" for e in EDGES))
    ref = next(r for r in payload["reference_profiles"]
               if r["scene"] == scene and r["control"] == "vibrance" and r["sign"] < 0)
    gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -" for p in ref["by_sat"])
    print(f"  {'LIGHTROOM (measured)':42} {gains}")
    for entry in payload["profiles"]:
        if entry["scene"] != scene or entry["control"] != "vibrance" or entry["sign"] > 0:
            continue
        gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -"
                         for p in entry["by_sat"])
        print(f"  {entry['candidate']:42} {gains}")
    print()

print("the reference's negative profile, both controls, all four scenes")
print(f"  {'control':11} {'scene':10} " + " ".join(f"{e:>6}" for e in EDGES))
for entry in payload["reference_profiles"]:
    if entry["sign"] > 0:
        continue
    gains = " ".join(f"{p['gain']:6.3f}" if p["gain"] is not None else "     -" for p in entry["by_sat"])
    print(f"  {entry['control']:11} {entry['scene']:10} {gains}")

print("\nnegative ranking (gain error, log2 RMS, and the excess over the reference's own floor)")
for entry in payload["ranked"]["vibrance_minus"]:
    print(f"  {entry['label']:42} {entry['rms']:6.3f} (x{2 ** entry['rms']:.2f})  "
          f"excess {entry['excess']:6.3f}")
