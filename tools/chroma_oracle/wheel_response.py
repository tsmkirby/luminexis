"""Check P5-04 held-out wheel-handle directions and monotonicity on bridge renders."""
import argparse
from collections import defaultdict
import csv
import math
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path, help="inverse.csv from the calibration sweep")
    args = parser.parse_args()
    grouped = defaultdict(list)
    with args.capture.open(newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            if row["handle"] == row["zone"]:
                grouped[row["image"]].append(row)
    if "ramp" not in grouped or len(grouped) < 2:
        raise SystemExit("expected a held-out grey ramp and corpus measurements")

    passed = True
    for image, rows in grouped.items():
        errors = []
        series = defaultdict(list)
        empty = set()
        for row in rows:
            zone = int(row["zone"])
            if int(row["count"]) == 0:
                empty.add(zone)
                continue
            x, y = float(row["dx"]), float(row["dy"])
            hue, radius = float(row["wheel_hue"]), float(row["wheel_radius"])
            magnitude = math.hypot(x, y)
            # A zero response has no direction and fails the direction gate.
            measured = math.degrees(math.atan2(y, x))
            errors.append(abs((measured - hue + 180) % 360 - 180) if magnitude else 180)
            series[zone, hue].append((radius, magnitude))
        limit = 5 if image == "ramp" else 10
        misses = sum(error > limit for error in errors)
        nonmonotonic = 0
        for samples in series.values():
            magnitudes = [magnitude for _, magnitude in sorted(samples)]
            nonmonotonic += any(a > b for a, b in zip(magnitudes, magnitudes[1:]))
        worst = max(errors, default=0.0)
        print(f"{image}: {misses}/{len(errors)} outside ±{limit}°, worst {worst:.2f}°, "
              f"{nonmonotonic}/{len(series)} nonmonotonic, empty zones {sorted(empty)}")
        passed &= misses == 0 and nonmonotonic == 0 and not empty
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
