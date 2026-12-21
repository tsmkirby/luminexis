"""Make native-pixel crop grids and measure local channel edge positions."""

import argparse
import csv
import math
from statistics import mean
import subprocess
from tempfile import TemporaryDirectory
import time

from p536_ca_review import DT, REVIEW, SCRATCH, TOOLS, run


GM = TOOLS / "gm.exe"
# Edge endpoints use darktable's full-frame coordinates. GreyCard's active
# window origin differs from darktable's on D70s and X100T.
REGIONS = {
    "leica": [
        ("left-roof", (250, 620, 260, 180), (280, 756, 450, 728), 8, (0, 0)),
        ("right-roof", (4500, 20, 240, 130), (4530, 69, 4710, 38), 8, (0, 0)),
    ],
    "d70s": [
        ("mast", (2250, 470, 200, 200), (2345, 486, 2345, 516), 5, (-15, -7)),
        ("right-spar", (2570, 820, 200, 200), (2720, 872, 2755, 871), 3, (-15, -7)),
    ],
    "x100t-check": [
        ("left-ridge", (240, 2230, 260, 180), (268, 2378, 321, 2356), 8, (-20, -16)),
    ],
    "d2h-chart": [
        ("colour-patches", (650, 660, 670, 425), None, 0, (-8, -8)),
    ],
    "leica-sl2": [
        ("upper-left", (0, 0, 380, 260), None, 0, (0, 0)),
    ],
}
ORDER = ("dt-baseline dt-raw dt-rgb dt-both gc-baseline gc-raw dt-raw-guarded "
         "dt-rgb-max gc-defringe gc-raw-defringe dt-lens-tca dt-lens-tca-rgb "
         "dt-baseline-defringe dt-both-defringe dt-baseline-native-tca "
         "dt-rgb-native-tca gc-baseline-native-tca gc-raw-native-tca gc-lens gc-raw-lens").split()


def byte_crop(source, bounds):
    x, y, w, h = bounds
    ppm = run([GM, "convert", source, "-crop", f"{w}x{h}+{x}+{y}", "+repage",
               "-depth", "8", "+profile", "*", "PPM:-"],
              stdout=subprocess.PIPE, check=True).stdout
    magic, dimensions, maxval, pixels = ppm.split(b"\n", 3)
    assert magic == b"P6" and dimensions == f"{w} {h}".encode() and maxval == b"255"
    assert len(pixels) == 3 * w * h
    return pixels


def bilinear(pixels, width, x, y, channel):
    col, row = math.floor(x), math.floor(y)
    index = 3 * (row * width + col) + channel
    u, v = x - col, y - row
    stride = width * 3
    low = (1 - u) * pixels[index] + u * pixels[index + 3]
    high = (1 - u) * pixels[index + stride] + u * pixels[index + stride + 3]
    return (1 - v) * low + v * high


def measure(pixels, width, edge, radius):
    x, y, end_x, end_y = edge
    dx, dy = end_x - x, end_y - y
    length = math.hypot(dx, dy)
    nx, ny = -dy / length, dx / length
    steps = range(-radius * 4, radius * 4 + 1)
    offsets, contrasts = [], []
    for channel in range(3):
        profile = [mean(bilinear(pixels, width, x + dx * t / 31 + nx * step / 4,
                                 y + dy * t / 31 + ny * step / 4, channel)
                        for t in range(32)) for step in steps]
        low, high = mean(profile[:3]), mean(profile[-3:])
        contrasts.append(high - low)
        if abs(high - low) < 8:
            return None
        normalized = [(value - low) / (high - low) for value in profile]
        crossings = [(steps[i] + (0.5 - a) / (b - a)) / 4
                     for i, (a, b) in enumerate(zip(normalized, normalized[1:])) if a <= 0.5 < b]
        if len(crossings) != 1:
            return None
        offsets.append(crossings[0])
    red, green, blue = offsets
    return [round(value, 3) for value in
            (red - green, blue - green, max(offsets) - min(offsets), green, *contrasts)]


def rendered_optic(label, mode):
    folder = REVIEW / label
    exe = SCRATCH / "release/p536-defringe.exe"
    variants = ("dt-baseline", "dt-both")
    options = []
    if mode == "native-tca":
        variants = ("dt-baseline", "dt-rgb", "gc-baseline", "gc-raw")
        options = [DT.parent.parent / "share/lensfun/version_1/compact-fujifilm.xml"]
    for variant in variants:
        source = folder / f"{variant}.png"
        output = folder / f"{variant}-{mode}.png"
        start = time.perf_counter()
        ppm = run([GM, "convert", source, "-depth", "8", "+profile", "*", "PPM:-"],
                  stdout=subprocess.PIPE, check=True).stdout
        processed = run([exe, *options], input=ppm, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        log = output.with_suffix(".log")
        log.write_bytes(processed.stderr)
        processed.check_returncode()
        run([GM, "convert", "PPM:-", output], input=processed.stdout, check=True)
        wall = time.perf_counter() - start
        with log.open("a", encoding="utf-8") as stream:
            stream.write(f"wall_seconds={wall:.4f}\n")


def chart_deltas(folder):
    with (folder / "chart-deltas.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["region", "variant", "mean_chroma_change_codes", "p95_chroma_change_codes"])
        for region, (x, y, w, h) in {"salmon-left-edge": (1039, 710, 22, 64),
                                     "salmon-interior": (1102, 710, 22, 64)}.items():
            baselines = {}
            for variant in ORDER:
                source = folder / f"{variant}.png"
                if not source.is_file():
                    continue
                engine = variant[:2]
                dx, dy = (-8, -8) if engine == "gc" else (0, 0)
                pixels = byte_crop(source, (x + dx, y + dy, w, h))
                chroma = [(r - g, b - g) for r, g, b in zip(pixels[::3], pixels[1::3], pixels[2::3])]
                baseline = baselines.setdefault(engine, chroma)
                delta = sorted(math.hypot(r - a, b - b0) for (r, b), (a, b0) in zip(chroma, baseline))
                writer.writerow([region, variant, round(mean(delta), 3), round(delta[int(0.95 * len(delta))], 3)])


def compare(label):
    folder = REVIEW / label
    with TemporaryDirectory(dir=SCRATCH) as path, (folder / "edges.csv").open("w", newline="") as stream:
        scratch = SCRATCH / path
        writer = csv.writer(stream)
        writer.writerow(["edge", "variant", "r_minus_g", "b_minus_g", "span_px",
                         "g_position", "r_contrast", "g_contrast", "b_contrast"])
        for region, (x, y, w, h), edge, radius, (gc_dx, gc_dy) in REGIONS[label]:
            for variant in ORDER:
                source = folder / f"{variant}.png"
                if not source.is_file():
                    continue
                dx, dy = (gc_dx, gc_dy) if variant.startswith("gc-") else (0, 0)
                pixels = byte_crop(source, (x + dx, y + dy, w, h))
                (scratch / f"{variant}.ppm").write_bytes(f"P6\n{w} {h}\n255\n".encode() + pixels)
                if edge and variant not in ("gc-lens", "gc-raw-lens"):
                    x1, y1, x2, y2 = edge
                    values = measure(pixels, w, (x1 - x, y1 - y, x2 - x, y2 - y), radius)
                    writer.writerow([region, variant, *(values if values else ["rejected"])])
            for zoom in (100, 200):
                tiles = []
                for variant in ORDER:
                    original = scratch / f"{variant}.ppm"
                    if original.is_file():
                        tile = scratch / f"{variant}.png"
                        run([GM, "convert", original, "-sample", f"{zoom}%", tile], check=True)
                        tiles.append(tile)
                run([GM, "montage", "-font", "Arial", "-pointsize", "16", "-label", "%f",
                     *tiles, "-tile", "3x", "-geometry", "+4+4", "-depth", "8",
                     folder / f"{region}-{zoom}.png"], check=True)
    if label == "d2h-chart":
        chart_deltas(folder)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("label", choices=REGIONS, nargs="+")
    parser.add_argument("--rendered-optic", choices=("defringe", "native-tca"))
    args = parser.parse_args()
    for variant_label in args.label:
        if args.rendered_optic:
            rendered_optic(variant_label, args.rendered_optic)
        compare(variant_label)
