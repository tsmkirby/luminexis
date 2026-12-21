"""Run both offscreen corpus captures and guard the input files by SHA-256."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

parser = argparse.ArgumentParser()
parser.add_argument("runtime", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("corpus", type=Path, nargs="+")
parser.add_argument("--workers", type=int, choices=(1, 8), required=True)
parser.add_argument("--native", type=Path)
parser.add_argument("--capture", type=Path)
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
extensions = {
    ".cr3", ".nef", ".dng", ".crw", ".cr2", ".raf", ".nrw", ".orf", ".erf",
    ".3fr", ".dcr", ".kdc", ".sti", ".rwl", ".rw2", ".pef", ".mos", ".iiq",
    ".srw", ".arw", ".mrw", ".x3f", ".jpg", ".jpeg", ".tif", ".tiff", ".png", ".pfm",
}
for root in args.corpus:
    if not root.is_dir():
        parser.error(f"corpus root missing: {root}")
paths = sorted(
    {p.absolute() for folder in args.corpus for p in folder.rglob("*")
     if p.is_file() and p.suffix.lower() in extensions}
)
if not paths:
    parser.error("no source photos")
suffix = str(args.workers)
manifest = out / f"photos-{suffix}.txt"
manifest.write_text("".join(f"{p.as_posix()}\n" for p in paths), encoding="utf-8")

def hashes():
    result = {}
    for p in paths:
        with p.open("rb") as f:
            result[p.as_posix()] = hashlib.file_digest(f, "sha256").hexdigest()
    return result

runtime = args.runtime.resolve()
env = dict(os.environ)
env["PATH"] = str(runtime / "bin") + os.pathsep + env["PATH"]
env.update(LX_THREADS=suffix, OMP_NUM_THREADS=suffix, OMP_DYNAMIC="FALSE")
if args.native is None:
    config = out / f"config-{suffix}"
    cache = out / f"cache-{suffix}"
    config.mkdir(exist_ok=True)
    cache.mkdir(exist_ok=True)
    label = "oracle"
    command = [args.capture.resolve() if args.capture else out / "capture.exe", runtime / "share/darktable", config, cache, suffix, manifest]
else:
    label = "native"
    command = [args.native.resolve(), out / f"oracle-{suffix}.tsv"]

before = hashes()
t0 = time.perf_counter()
try:
    with (out / f"{label}-{suffix}.tsv").open("wb") as log, (out / f"{label}-{suffix}.stderr").open("wb") as err:
        result = subprocess.run(command, env=env, cwd=out, stdout=log, stderr=err, timeout=600)
finally:
    elapsed = time.perf_counter() - t0
    after = hashes()
    (out / f"{label}-{suffix}-hashes.json").write_text(
        json.dumps({"before": before, "after": after}, indent=2), encoding="utf-8"
    )
    if after != before:
        raise SystemExit("source photo hashes differ")
    print(f"{label} {suffix} workers: {len(paths)} unchanged SHA-256 hashes, elapsed {elapsed:.3f} s")
raise SystemExit(result.returncode)

