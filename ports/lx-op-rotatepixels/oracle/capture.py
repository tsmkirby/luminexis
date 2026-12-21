"""Capture rotatepixels fixtures at one and eight workers."""
import argparse
import os
from pathlib import Path
import struct
import subprocess
import sys
from statistics import median

FILTERS = ("bilinear", "bicubic", "lanczos2", "lanczos3")
# name, rotation position, aspect, iscale, full input, supplied, output, override, prior enable
CASES = (
    ("full", 31, 1.0, 1.0, (0, 0, 61, 63, 1.0),
     (0, 0, 61, 63, 1.0), (0, 0, 0, 0, 1.0), None, 1),
    ("tile", 35, 0.5, 1.0, (0, 0, 81, 78, 1.0),
     (5, 30, 49, 32, 1.0), (11, 3, 21, 23, 1.0), None, 1),
    ("scaled", 33, 1.25, 0.75, (0, 0, 80, 80, 1.0),
     (2, 3, 46, 43, 0.625), (7, 5, 23, 31, 0.625), (4, 22, -37.5), 1),
    ("edge", 0, 0.5, 1.0, (0, 0, 27, 28, 1.0),
     (0, 0, 27, 28, 1.0), (-3, -2, 37, 34, 1.0), None, 1),
    ("identity", 0, 2.0, 1.0, (0, 0, 22, 23, 1.0),
     (0, 0, 22, 23, 1.0), (-1, -1, 23, 24, 1.0), (0, 0, 0.0), 1),
    ("disabled", 21, 1.0, 1.0, (0, 0, 47, 48, 1.0),
     (0, 0, 47, 48, 1.0), (0, 0, 0, 0, 1.0), None, 0),
)

def capture(dt, out, name, kernel, repeats=0):
    env = os.environ.copy()
    env["PATH"] = str(dt / "install/bin") + os.pathsep + env["PATH"]
    for workers in (1, 8):
        run = subprocess.run([
            str(out / "capture.exe"),
            str(dt / "install/lib/darktable/plugins/librotatepixels.dll"),
            str(out / "capture.conf"), str(out / f"{name}.{workers}.out"),
            kernel, str(workers), str(repeats), str(out / f"{name}.in"),
        ], env=env, check=True, timeout=600, text=True, stdout=subprocess.PIPE)
        timings = [float(line.split("=")[1]) for line in run.stdout.splitlines() if line.startswith("cpu_ms=")]
        if repeats:
            if len(timings) != repeats:
                raise RuntimeError(f"{name}: expected {repeats} timings, captured {timings}")
            print(f"{name} darktable CPU {workers} worker(s): {median(timings):.3f} ms median, samples {timings}", flush=True)

def synthetic(dt, out):
    for case, position, aspect, iscale, full, supplied, requested, override, enabled in CASES:
        for kernel in FILTERS:
            name = f"{case}-{kernel}"
            with (out / f"{name}.in").open("wb") as data:
                data.write(struct.pack("<Iff", position, aspect, iscale))
                for roi in (full, supplied, requested):
                    data.write(struct.pack("<iiiif", *roi))
                count = 7 if case in ("edge", "identity") else 137
                data.write(struct.pack("<IIfIII", *(override or (0, 0, 0.0)),
                                       override is not None, enabled, count))
                for i in range(count):
                    data.write(struct.pack("<ff", (i * 13 % 159 - 51) / 8, (i * 37 % 181 - 59) / 7))
                for i in range(supplied[2] * supplied[3] * 4):
                    data.write(struct.pack("<f", (i * 3299 % 65521 - 18034) / 65536))
            capture(dt, out, name, kernel)


def corpus(dt, out, root):
    import hashlib

    names = {
        "finepix-s2pro": "Fujifilm_-_FinePix_S2Pro_-_3_2.RAF",
        "finepix-s5000": "Fujifilm_-_FinePix_S5000_-_4_3.RAF",
    }
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join((str(dt / "install/bin"), str(Path(sys.executable).parent), env["PATH"]))
    config = out / "corpus-config"
    cache = out / "corpus-cache"
    config.mkdir(exist_ok=True)
    cache.mkdir(exist_ok=True)
    for case, file in names.items():
        path = root / "fujifilm" / file
        with path.open("rb") as original:
            before = hashlib.file_digest(original, "sha256").hexdigest()
        name = case + "-lanczos3"
        try:
            subprocess.run([
                str(out / "corpus.exe"), str(path), str(out / f"{name}.in"),
                str(dt / "install/share/darktable"), str(dt / "install/lib/darktable"),
                str(config), str(cache),
            ], cwd=out, env=env, check=True, timeout=600)
        finally:
            with path.open("rb") as original:
                after = hashlib.file_digest(original, "sha256").hexdigest()
            print(f"{file} SHA-256 before {before} after {after}", flush=True)
            if before != after:
                raise RuntimeError(f"source changed during capture: {path}")
        capture(dt, out, name, "lanczos3", repeats=7)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("darktable", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("corpus", nargs="?", type=Path)
    parser.add_argument("--timing", action="store_true", help="retime the two previously captured inputs")
    args = parser.parse_args()
    dt = args.darktable.resolve()
    out = args.output.resolve()
    if args.timing:
        for case in ("finepix-s2pro", "finepix-s5000"):
            capture(dt, out, f"{case}-lanczos3", "lanczos3", repeats=7)
    elif args.corpus:
        corpus(dt, out, args.corpus.resolve())
    else:
        synthetic(dt, out)
