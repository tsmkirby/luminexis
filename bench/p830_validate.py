"""P8-30: validate the reference model against two independent published measurements.

1. McNamee (Society of Photographers, 2023) put a Macbeth ColorChecker Classic through Lightroom
   and measured the Lab chroma change of each patch at Vibrance -20/-40 and Saturation -20/-40:
       Vibrance -20  average -7.33, largest 10 % -15.36, max -16.19
       Saturation -20 average -7.85, largest 10 % -25.35, max -29.89
       Vibrance -40  average -13.35, largest 10 % -26.92, max -28.36
       Saturation -40 average -15.05, largest 10 % -44.35, max -49.82
   If the model's law is right, applying it to the chart's own sRGB values must reproduce those
   statistics. This is a check on the *shape*, not a fit: nothing here is tuned.

2. rawmakase's own parity report: `raw_vibrance.bin` reproduces Camera Raw 18.7 to 0.044-0.161
   mean dE00 on a 384-patch probe. That is the table's own accuracy, quoted, not re-measured.

The ColorChecker values are the standard published sRGB patch table (BabelColor's CC24 averages,
which is what McNamee measured through BabelColor). They are a colour chart, not Adobe data.
"""
import json
from pathlib import Path

import numpy as np

from p816_color import linear_to_lab, srgb_decode
from p830_lightroom import apply

REVIEW = Path("D:/Dev-temp/luminexis/P8-30/review")

# BabelColor CC24 sRGB averages (8-bit), the chart's own patch values.
CC24 = {
    "dark skin": (115, 82, 68), "light skin": (194, 150, 130), "blue sky": (98, 122, 157),
    "foliage": (87, 108, 67), "blue flower": (133, 128, 177), "bluish green": (103, 189, 170),
    "orange": (214, 126, 44), "purplish blue": (80, 91, 166), "moderate red": (193, 90, 99),
    "purple": (94, 60, 108), "yellow green": (157, 188, 64), "orange yellow": (224, 163, 46),
    "blue": (56, 61, 150), "green": (70, 148, 73), "red": (175, 54, 60),
    "yellow": (231, 199, 31), "magenta": (187, 86, 149), "cyan": (8, 133, 161),
    "white 9.5": (243, 243, 242), "neutral 8": (200, 200, 200), "neutral 6.5": (160, 160, 160),
    "neutral 5": (122, 122, 121), "neutral 3.5": (85, 85, 85), "black 2": (52, 52, 52),
}

PUBLISHED = {
    ("vibrance", -20): dict(average=-7.33, largest10=-15.36, maximum=-16.19),
    ("saturation", -20): dict(average=-7.85, largest10=-25.35, maximum=-29.89),
    ("vibrance", -40): dict(average=-13.35, largest10=-26.92, maximum=-28.36),
    ("saturation", -40): dict(average=-15.05, largest10=-44.35, maximum=-49.82),
}


def chroma(encoded):
    lab = linear_to_lab(srgb_decode(encoded))
    return np.hypot(lab[..., 1], lab[..., 2])


def main():
    names = list(CC24)
    chart = np.array([CC24[n] for n in names], float) / 255.0
    chart = chart[None, :, :]                     # one row of 24 patches
    base_c = chroma(chart)[0]
    rows = []
    print("the model against McNamee's ColorChecker measurement (Lab chroma change)")
    print(f"  {'control':11} {'slider':>7} {'published avg':>14} {'model avg':>10} "
          f"{'published max':>14} {'model max':>10}")
    for (control, slider), published in PUBLISHED.items():
        after = apply(chart, control, slider / 100.0)[0]
        change = chroma(after) - base_c
        # a neutral patch has no hue, so it cannot lose chroma; McNamee's BabelColor readings
        # include the four neutral patches, whose change is ~0 in both
        row = dict(control=control, slider=slider,
                   published=published,
                   model=dict(average=float(change.mean()),
                              largest10=float(np.sort(change)[:3].mean()),
                              maximum=float(change.min())),
                   per_patch={n: float(c) for n, c in zip(names, change)})
        rows.append(row)
        print(f"  {control:11} {slider:7d} {published['average']:14.2f} {row['model']['average']:10.2f} "
              f"{published['maximum']:14.2f} {row['model']['maximum']:10.2f}")

    print("\nthe per-patch change, vibrance -40 (published max -28.36 is a saturated patch)")
    row = next(r for r in rows if r["control"] == "vibrance" and r["slider"] == -40)
    for name, value in sorted(row["per_patch"].items(), key=lambda kv: kv[1]):
        print(f"  {name:16} {value:+7.2f}")

    # the ordering test: which control desaturates an already-saturated patch more
    print("\nthe published ordering: Saturation must hit rich patches far harder than Vibrance")
    for slider in (-20, -40):
        v = next(r for r in rows if r["control"] == "vibrance" and r["slider"] == slider)
        s = next(r for r in rows if r["control"] == "saturation" and r["slider"] == slider)
        print(f"  {slider:+d}: model vibrance min {v['model']['maximum']:+.2f} vs "
              f"saturation min {s['model']['maximum']:+.2f}  "
              f"(published {v['published']['maximum']:+.2f} vs {s['published']['maximum']:+.2f})")

    (REVIEW / "validation.json").write_text(
        json.dumps(dict(rows=rows, chart=CC24,
                        published=[dict(control=c, slider=s, **v) for (c, s), v in PUBLISHED.items()],
                        note="the model applied to the chart's own sRGB values, nothing tuned"),
                   indent=1), encoding="utf8")
    print(f"\n-> {REVIEW / 'validation.json'}")


if __name__ == "__main__":
    main()
