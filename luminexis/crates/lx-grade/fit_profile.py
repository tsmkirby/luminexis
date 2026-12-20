"""Fit the Live profile from the native seed or a fresh grey-ramp training sweep."""

import bisect
import ast
import csv
import json
import math
import re
import sys
from pathlib import Path

TAU = 2 * math.pi
N = 720
ORDER = 6


def wrap(angle):
    return (angle + math.pi) % TAU - math.pi


def fit_periodic(points):
    """Fit on a uniformly sampled periodic linear interpolation.

    The Fourier columns are orthogonal on the uniform grid, so the
    coefficients are the discrete Fourier projections (ordinary least squares).
    """
    points = sorted(points)
    angles = [p[0] for p in points]
    extended = [(points[-1][0] - TAU, points[-1][1]), *points,
                (points[0][0] + TAU, points[0][1])]
    samples = []
    for i in range(N):
        theta = TAU * i / N
        index = bisect.bisect_right(angles, theta)
        lo, hi = extended[index:index + 2]
        fraction = (theta - lo[0]) / (hi[0] - lo[0])
        samples.append(lo[1] + fraction * (hi[1] - lo[1]))
    coefficients = [sum(samples) / N]
    for order in range(1, ORDER + 1):
        for term in (math.cos, math.sin):
            coefficients.append(2 / N * sum(
                value * term(order * TAU * i / N)
                for i, value in enumerate(samples)))
    return coefficients


def fit(rows):
    hues, gains = [], []
    for zone in range(3):
        points = []
        for row in rows:
            if (row["image"] == "ramp" and int(row["handle"]) == int(row["zone"]) == zone
                    and float(row["native_chroma"]) == 0.1):
                native = math.radians(float(row["native_hue"]) - 30.0)
                dx, dy = float(row["dx"]), float(row["dy"])
                wheel = math.atan2(dy, dx) % TAU
                points.append((wheel, wrap(native - wheel), math.hypot(dx, dy)))
        if len(points) < 2 * ORDER + 1:
            raise ValueError(f"insufficient calibration points for zone {zone}")
        hues.append(fit_periodic([(wheel, correction) for wheel, correction, _ in points]))
        gains.append(fit_periodic([(wheel, math.log(0.1 * 0.035 / response))
                                   for wheel, _, response in points]))
    return hues, gains


def basis(theta, radius):
    harmonic = [1.0] + [term(order * theta) for order in range(1, ORDER + 1)
                        for term in (math.cos, math.sin)]
    return [value * (radius - 0.5) ** power for power in range(3) for value in harmonic]


def least_squares(samples):
    size = 3 * (2 * ORDER + 1)
    matrix = [[0.0] * (size + 1) for _ in range(size)]
    for vector, answer in samples:
        for i, value in enumerate(vector):
            for j, other in enumerate(vector):
                matrix[i][j] += value * other
            matrix[i][-1] += value * answer
    for i in range(size):
        matrix[i][i] += 0.001
    for i in range(size):
        pivot = max(range(i, size), key=lambda j: abs(matrix[j][i]))
        matrix[i], matrix[pivot] = matrix[pivot], matrix[i]
        scale = matrix[i][i]
        matrix[i] = [value / scale for value in matrix[i]]
        for j in range(size):
            if j != i:
                scale = matrix[j][i]
                matrix[j] = [a - scale * b for a, b in zip(matrix[j], matrix[i])]
    values = [row[-1] for row in matrix]
    return [values[i:i + 2 * ORDER + 1] for i in range(0, size, 2 * ORDER + 1)]


def read_profile(path, name):
    source = Path(path).read_text(encoding="utf-8")
    values = ast.literal_eval(re.search(rf"pub const {name}:.*? = (\[.*?\]);", source, re.S)[1])
    if isinstance(values[0][0], float):
        values = [[row, [0.0] * len(row), [0.0] * len(row)] for row in values]
    return values


def refit(rows, previous):
    old_hue, old_gain = (read_profile(previous, name) for name in ("HUE", "GAIN"))
    old_oklab = "OKLAB_BASIS: bool = true" in Path(previous).read_text(encoding="utf-8")
    fixture = Path(__file__).parent.parent / "lx-chroma/tests/fixtures/wheel.json"
    knots = json.loads(fixture.read_text(encoding="utf-8"))["wheel_to_oklab"][:1440]
    def oklab(angle):
        position = math.degrees(angle % TAU) * 4
        index = min(int(position), 1439)
        low = knots[index][1]
        high = knots[(index + 1) % 1440][1]
        return math.radians((low + (position - index) * ((high - low) % 360)) % 360)
    hues, gains = [], []
    for zone in range(3):
        hue_samples, gain_samples = [], []
        settings = set()
        for row in rows:
            if row["image"] != "ramp" or int(row["handle"]) != zone or int(row["zone"]) != zone:
                continue
            theta = math.radians(float(row["wheel_hue"]))
            radius = float(row["wheel_radius"])
            settings.add((float(row["wheel_hue"]), radius))
            x, y = float(row["dx"]), float(row["dy"])
            measured = math.atan2(y, x) % TAU
            magnitude = math.hypot(x, y)
            theta = oklab(theta) if old_oklab else theta
            vector = basis(theta, radius)
            native = theta + sum(a * b for a, b in zip(vector, sum(old_hue[zone], [])))
            gain = sum(a * b for a, b in zip(vector, sum(old_gain[zone], [])))
            measured = oklab(measured)
            inverse = basis(measured, radius)
            hue_samples.append((inverse, wrap(native - measured)))
            gain_samples.append((inverse, gain + math.log(radius * 0.035 / magnitude)))
        expected = {(hue, radius) for hue in range(0, 360, 15)
                    for radius in (0.1, 0.25, 0.5, 0.75, 1.0)}
        if len(hue_samples) != len(expected) or settings != expected:
            raise ValueError("expected all 120 training settings per zone")
        hues.append(least_squares(hue_samples))
        gains.append(least_squares(gain_samples))
    return hues, gains


def main():
    live = sys.argv[1] == "--live"
    input_path, output_path = sys.argv[2:4] if live else sys.argv[1:3]
    with open(input_path, newline="", encoding="utf-8") as source:
        rows = list(csv.DictReader(source))
    if live:
        hues, gains = refit(rows, sys.argv[4])
        output = ["// Generated by fit_profile.py --live from the P5-13 grey-ramp training sweep."]
    else:
        hues, gains = fit(rows)
        hues, gains = ([[row, [0.0] * len(row), [0.0] * len(row)] for row in values]
                       for values in (hues, gains))
        output = ["// Generated by fit_profile.py from the P5-04 grey-ramp sweep."]
    output.append(f"pub const OKLAB_BASIS: bool = {str(live).lower()};")
    for name, values in (("HUE", hues), ("GAIN", gains)):
        output.append(f"pub const {name}: [[[f32; {2 * ORDER + 1}]; 3]; 3] = [")
        for zone in values:
            output.append("    [")
            for row in zone:
                output.append("        [" + ", ".join(f"{value:.8f}" for value in row) + "],")
            output.append("    ],")
        output.append("];")
    # Scene-Y pivots retained from the partition-mask ramp measurements.
    output.append("pub const CROSSOVERS: [f32; 3] = [0.37, 0.67, 0.035];")
    Path(output_path).write_text("\n".join(output) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
