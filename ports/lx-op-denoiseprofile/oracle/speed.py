"""Benchmark equal-ROI denoise on camera RGB taps from corpus RAW exports."""
import argparse
import os
from pathlib import Path
import re
import struct
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("darktable", type=Path)
parser.add_argument("work", type=Path)
parser.add_argument("cpu", type=Path)
parser.add_argument("gpu", type=Path)
parser.add_argument("--image", action="append", required=True)
parser.add_argument("--reuse-reference-timings", action="store_true",
                    help="reuse recorded darktable and Rust CPU timings for the same taps and rebuild the CPU reference pixels")
args = parser.parse_args()

work = args.work.resolve()
install = args.darktable.resolve() / "install"
plugin = install / "lib/darktable/plugins/libdenoiseprofile.dll"
env = os.environ | {"PATH": str(install / "bin") + os.pathsep + os.environ["PATH"]}
configs = [(0, 0), (3, 0), (1, 0), (1, 1), (4, 0), (4, 1)]
time_re = re.compile(r"^(\d+\.\d+) ms$", re.M)


def run(exe, usage, workers, roi):
    process = subprocess.run([str(arg) for arg in [*exe, *usage]], text=True,
        capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW, timeout=600,
        env=env | {"OMP_NUM_THREADS": str(workers), "OMP_DYNAMIC": "FALSE", "P494_ROI": roi})
    report = process.stdout + process.stderr
    timings = time_re.search(report)
    return timings.group(1) if process.returncode == 0 and timings else f"error {process.returncode}", report


def dimensions(folder):
    path = next(folder.rglob("*denoiseprofile*in*.pfm"))
    with path.open("rb") as source:
        assert source.readline().strip() == b"PF"
        return tuple(map(int, source.readline().split()))


gate_failures = 0
for image in args.image:
    path = work / "raw" / image
    fw, fh = dimensions(path / "full")
    for label in ("fit", "full"):
        folder = path / label
        width, height = dimensions(folder)
        params = folder / "speed-params.bin"
        rust_out = folder / "rust.f32"
        output = folder / "backend.f32"
        gpu_out = folder / "gpu.f32"
        roi = f"{fw},{fh},{min(1, width / fw, height / fh)},1"
        for mode, color in configs:
            name = f"{image} {label} {width}x{height} {mode}/{color}"
            params.write_bytes(
                struct.pack("<14fi", 1, 3, 1, 1, 0, 0, 0.1, 1,
                            0.0001, 0.0001, 0.0001, 0, 0, 0, mode)
                + struct.pack("<84f", *([i / 6 for i in range(7)] * 6), *([0.5] * 42))
                + struct.pack("<5i", 1, 1, 1, color, 1)
            )
            source = folder / "input.f32"
            common = [params, source]
            cpu_oracle = [work / "capture.exe", plugin]
            repeats = 3
            capture = {}
            for key, exe, out, workers, options in [
                ("dt8", cpu_oracle, output, 8, ()),
                ("dt32", cpu_oracle, output, 32, ()),
                ("cl", cpu_oracle, output, 8, (install/"share/darktable", path/"cfg", path/"cache")),
                ("cpu8", [args.cpu.resolve()], rust_out, 8, ()),
                ("gpu", [args.gpu.resolve()], gpu_out, 1, ()),
            ]:
                log = folder / f"{mode}-{color}-{key}.log"
                reuse = args.reuse_reference_timings and key != "gpu"
                if reuse:
                    report = log.read_text(encoding="utf-8")
                    timing = time_re.search(report)
                    value = timing.group(1) if timing else "missing recorded timing"
                if not reuse or key == "cpu8":
                    try:
                        measured, report = run(exe, [*common, out, width, height, workers,
                                                     0 if reuse else repeats, *options], workers, roi)
                    except subprocess.TimeoutExpired as exc:
                        measured, report = "timeout (killed at 600 s)", str(exc)
                    if not reuse:
                        log.write_text(report, encoding="utf-8")
                    if not reuse or measured.startswith(("error", "timeout")):
                        value = measured
                capture[key] = value
                print(name, key, value, flush=True)
            try:
                darktable = min(float(capture[key]) for key in ("dt8", "dt32", "cl"))
                native = min(float(capture[key]) for key in ("cpu8", "gpu"))
            except ValueError:
                print(name, "incomplete timing", flush=True)
                gate_failures += 1
                continue
            if native > darktable:
                print(name, f"speed gate failed ({native:.3f} vs {darktable:.3f} ms)", flush=True)
                gate_failures += 1
            if capture["gpu"].replace(".", "").isdigit():
                comparison = subprocess.run([args.cpu.resolve(), "compare", rust_out, gpu_out],
                    text=True, capture_output=True, timeout=600, creationflags=subprocess.CREATE_NO_WINDOW)
                print(name, comparison.stdout.strip(), flush=True)
                gate_failures += comparison.returncode != 0

if gate_failures:
    raise SystemExit(f"{gate_failures} RAW speed or pixel gates failed")
