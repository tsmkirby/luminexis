"""Check P5-04 held-out wheel-handle directions and monotonicity on bridge renders."""
import argparse
from collections import defaultdict
import csv
import math
from pathlib import Path


def direction_error(measured, requested):
    return abs((measured - requested + 180) % 360 - 180)


def native_directions(path):
    observed = defaultdict(list)
    with path.open(newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            x, y = float(row["dx"]), float(row["dy"])
            if row["handle"] == row["zone"] and int(row["count"]) and (x or y):
                observed[row["image"], int(row["zone"])].append(math.degrees(math.atan2(y, x)))
    return observed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path, help="inverse.csv from the calibration sweep")
    parser.add_argument("--ramp-only", action="store_true", help="diagnose a ramp-only run")
    parser.add_argument("--native", type=Path, help="check direction misses for single-handle witnesses")
    parser.add_argument("--leakage-bound", type=float,
                        help="maximum off-zone peak / on-zone peak for each measurable handle")
    args = parser.parse_args()
    if args.leakage_bound is not None and not 0 <= args.leakage_bound <= 1:
        parser.error("--leakage-bound must be between 0 and 1")
    witnesses = native_directions(args.native) if args.native else {}
    grouped = defaultdict(list)
    leakage = defaultdict(lambda: [0.0] * 3)
    measured_zones = defaultdict(set)
    with args.capture.open(newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            handle, zone = int(row["handle"]), int(row["zone"])
            if int(row["count"]):
                measured_zones[row["image"], handle].add(zone)
                maximum = leakage[row["image"], handle]
                maximum[zone] = max(maximum[zone], math.hypot(float(row["dx"]), float(row["dy"])))
            if row["handle"] == row["zone"]:
                grouped[row["image"]].append(row)
    if "ramp" not in grouped or (not args.ramp_only and len(grouped) < 2):
        raise SystemExit("expected a held-out grey ramp and corpus measurements")

    passed = True
    expected = {(zone, hue + 7.5, radius) for zone in range(3) for hue in range(0, 360, 15)
                for radius in (0.1, 0.25, 0.5, 0.75, 1.0)}
    for image, rows in grouped.items():
        errors = []
        series = defaultdict(list)
        empty = set()
        clamped = 0
        clamp_misses = 0
        witnessed = 0
        limit = 5 if image == "ramp" else 10
        keys = {(int(row["zone"]), float(row["wheel_hue"]), float(row["wheel_radius"])) for row in rows}
        if keys != expected or len(rows) != len(expected):
            raise SystemExit(f"{image}: expected each of the {len(expected)} held-out settings once")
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
            error = direction_error(measured, hue) if magnitude else 180
            errors.append(error)
            if error > limit and any(direction_error(h, hue) <= limit
                                     for h in witnesses.get((image, zone), ())):
                witnessed += 1
            if row.get("clamped") == "true":
                clamped += 1
                clamp_misses += error > limit
            series[zone, hue].append((radius, magnitude))
        misses = sum(error > limit for error in errors)
        nonmonotonic = 0
        for samples in series.values():
            magnitudes = [magnitude for _, magnitude in sorted(samples)]
            nonmonotonic += any(a > b for a, b in zip(magnitudes, magnitudes[1:]))
        worst = max(errors, default=0.0)
        print(f"{image}: {misses}/{len(errors)} outside ±{limit}°, worst {worst:.2f}°, "
              f"{nonmonotonic}/{len(series)} nonmonotonic, empty zones {sorted(empty)}, "
              f"{clamped} clamped ({clamp_misses} direction misses)")
        if args.native:
            print(f"  {witnessed}/{misses} misses have a sampled single-handle direction witness")
        for handle, label in enumerate("SMH"):
            magnitudes = " / ".join(f"{v:.6f}" for v in leakage[image, handle])
            print(f"  {label} handle max response in S/M/H: {magnitudes}")
            if args.leakage_bound is not None:
                present = measured_zones[image, handle]
                peak = leakage[image, handle][handle]
                if handle not in present or peak == 0:
                    print(f"    leakage ratio undefined (empty or zero on-zone response)")
                    continue
                for zone in sorted(present - {handle}):
                    ratio = leakage[image, handle][zone] / peak
                    print(f"    {'SMH'[zone]} leakage ratio {ratio:.6f}")
                    passed &= ratio <= args.leakage_bound
        passed &= misses == 0 and nonmonotonic == 0 and not empty
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
