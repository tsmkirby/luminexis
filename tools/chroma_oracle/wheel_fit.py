"""Build wheel response columns and select native intervals for bridge refinement."""
import argparse
import csv
import math
import struct
from collections import defaultdict
from pathlib import Path


def read_columns(path):
    columns = defaultdict(dict)
    with path.open(newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            if row["image"] == "ramp":
                key = int(row["handle"]), float(row["native_hue"]), float(row["native_chroma"])
                columns[key][int(row["zone"])] = float(row["dx"]), float(row["dy"])
    if any(set(column) != {0, 1, 2} for column in columns.values()):
        raise ValueError(f"incomplete response column in {path}")
    return columns


def refinements(columns):
    """Flag intervals whose neighbouring secants suggest appreciable curvature."""
    rings = defaultdict(list)
    for handle, hue, chroma in columns:
        rings[handle, chroma].append(hue)
    for (handle, chroma), angles in sorted(rings.items()):
        angles.sort()
        for i, left in enumerate(angles):
            right = angles[(i + 1) % len(angles)]
            span = (right - left) % 360
            if span < 7:
                continue
            before, after = angles[i - 1], angles[(i + 2) % len(angles)]
            for zone in range(3):
                p, a, b, q = (columns[handle, angle, chroma][zone]
                              for angle in (before, left, right, after))
                mid = tuple((x + y) / 2 for x, y in zip(a, b))
                # Difference between piecewise-linear and cubic midpoint.
                curvature = [(b0 - p0) / ((right - before) % 360)
                             - (q0 - a0) / ((after - left) % 360)
                             for p0, a0, b0, q0 in zip(p, a, b, q)]
                correction = [v * span / 8 for v in curvature]
                if math.hypot(*correction) > max(0.0004, 0.035 * math.hypot(*mid)):
                    yield handle, (left + 0.43 * span) % 360, chroma
                    break


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--profile", action="store_true", help="pack a bridge tone-response capture")
    parser.add_argument("--near-neutral", action="store_true", help="add the intermediate C=0.035 ring")
    args = parser.parse_args()
    if args.profile:
        pack_profile(args.capture, args.output)
        return
    columns = read_columns(args.capture)
    with args.output.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerows(refinements(columns))
        if args.near_neutral:
            writer.writerows((handle, hue, 0.035) for handle in range(3) for hue in range(0, 360, 15))


def pack_profile(path, output):
    """Store measured OKLab displacement by baseline tone in a portable float format."""
    responses = defaultdict(dict)
    with path.open(newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            key = int(row["handle"]), float(row["hue"]), float(row["chroma"])
            responses[key][int(row["tone"])] = int(row["count"]), float(row["a"]), float(row["b"])
    baseline = responses.pop((-1, 0.0, 0.0))
    tones = range(24)
    if set(baseline) != set(tones) or any(set(column) != set(tones) for column in responses.values()):
        raise ValueError("missing ramp tone data")
    with output.open("wb") as stream:
        stream.write(b"LXW2")
        for tone in tones:
            stream.write(struct.pack("<Iff", *baseline[tone]))
        for (handle, hue, chroma), column in sorted(responses.items()):
            stream.write(struct.pack("<Iff", handle, hue, chroma))
            for tone in tones:
                # The encoded ramp can end below L*=100. Use its closest
                # measured tone for a brighter baseline photo sample.
                measured_tone = min((t for t in tones if column[t][0]), key=lambda t: abs(t - tone))
                stream.write(struct.pack("<ff", *column[measured_tone][1:]))


if __name__ == "__main__":
    main()
