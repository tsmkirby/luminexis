"""P8-34: PNG and compressed-TIFF size and time, darktable against the native exporter.

Same pixels on both sides: darktable-cli exports the D750 with one explicit XMP,
the native `p834_encode_speed` example renders the same edit and times only the
encoder plus write. Both run with 32 threads and report the median of five.

Usage: p834_export_speed.py --darktable ... --native ... --source ... --out ...
"""

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
sys.path.insert(0, str(REPO / "bench"))

from make_xmp import make_xmp, sharpen_params  # noqa: E402

CREATE_NO_WINDOW = 0x08000000
RUNS = 5

# label -> (extension, darktable settings, native label)
# darktable's TIFF compression menu is uncompressed (0), deflate (1) and
# deflate with predictor (2), and 2 is its default (darktableconfig.xml.in:2896,
# tiff.c:901). It has no LZW entry at all, so the LZW rows are ours alone and
# are reported without a reference.
FORMATS = {
    "png8": ("png", ["png/bpp=8"], "png8"),
    "png16": ("png", ["png/bpp=16"], "png16"),
    "tiff8-deflate": ("tif", ["tiff/bpp=8", "tiff/compress=2", "tiff/compresslevel=6",
                              "tiff/shortfile=FALSE"], "tiff8deflate"),
    "tiff16-deflate": ("tif", ["tiff/bpp=16", "tiff/compress=2", "tiff/compresslevel=6",
                               "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"], "tiff16deflate"),
    "tiff8-deflate-plain": ("tif", ["tiff/bpp=8", "tiff/compress=1", "tiff/compresslevel=6",
                                    "tiff/shortfile=FALSE"], "tiff8deflate"),
    "tiff16-deflate-plain": ("tif", ["tiff/bpp=16", "tiff/compress=1", "tiff/compresslevel=6",
                                     "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"],
                             "tiff16deflate"),
    "tiff8-lzw": ("tif", [], "tiff8lzw"),
    "tiff16-lzw": ("tif", [], "tiff16lzw"),
}
# Formats darktable cannot write: no reference file exists, only our figure.
OURS_ONLY = {"tiff8-lzw", "tiff16-lzw"}


def run(command, env, timeout=2400):
    started = time.perf_counter()
    code = subprocess.run(command, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                          timeout=timeout, creationflags=CREATE_NO_WINDOW, check=False).returncode
    return code, time.perf_counter() - started


def darktable(args, source, xmp, label, env):
    extension, options, _ = FORMATS[label]
    out = args.scratch / "dt" / f"{label}.{extension}"
    out.parent.mkdir(parents=True, exist_ok=True)
    settings = ["plugins/lighttable/export/metadata_flags=0", "metadata/resolution=300",
                "write_sidecar_files=never"]
    settings += [f"plugins/imageio/format/{option}" for option in options]
    command = [str(args.darktable), source.as_posix(), xmp.as_posix(), out.as_posix(),
               "--hq", "true", "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC",
               "--apply-custom-presets", "true", "--core",
               "--configdir", (args.scratch / "dtcfg").as_posix(),
               "--cachedir", (args.scratch / "dtcache").as_posix(),
               "--library", ":memory:", "--disable-opencl"]
    for setting in settings:
        command += ["--conf", setting]
    out.unlink(missing_ok=True)
    code, _ = run(command, env)
    if code or not out.is_file():
        raise RuntimeError(f"darktable {label} exited {code}")
    times = []
    for _ in range(RUNS):
        out.unlink(missing_ok=True)
        code, seconds = run(command, env)
        if code or not out.is_file():
            raise RuntimeError(f"darktable {label} exited {code} on a timed run")
        times.append(seconds)
    return out.stat().st_size, statistics.median(times), times


def native(args, source, xmp, env):
    """The example prints one line per format: label, bytes, median, runs."""
    log = args.scratch / "native.log"
    command = [str(args.native), source.as_posix(), xmp.as_posix(),
               (args.scratch / "lx").as_posix()]
    environment = dict(env, LX_TEST_FORBID_DTBRIDGE="1")
    with log.open("wb") as stream:
        code = subprocess.run(command, env=environment, stdin=subprocess.DEVNULL,
                              stdout=stream, stderr=subprocess.STDOUT,
                              creationflags=CREATE_NO_WINDOW, check=False,
                              timeout=2400).returncode
    if code:
        raise RuntimeError(f"native example exited {code}: {log}")
    text = log.read_text(encoding="utf-8", errors="replace")
    found = {}
    for line in text.splitlines():
        match = re.match(r"(\w+) (\d+) bytes, median ([\d.]+) s", line)
        if match:
            found[match.group(1)] = {"bytes": int(match.group(2)),
                                     "seconds": float(match.group(3))}
    return found, text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable", type=Path, required=True)
    parser.add_argument("--native", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--format", action="append", default=[])
    parser.add_argument("--skip-darktable", action="store_true")
    args = parser.parse_args()
    labels = args.format or list(FORMATS)
    args.scratch.mkdir(parents=True, exist_ok=True)
    args.out.mkdir(parents=True, exist_ok=True)
    xmp = args.scratch / "edit.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
    native_xmp = args.scratch / "edit-native.xmp"
    native_xmp.write_text(
        xmp.read_text(encoding="utf-8").replace(
            ' darktable:blendop_version="14" darktable:blendop_params="'
            'gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="', ""),
        encoding="utf-8")
    env = dict(os.environ, OMP_NUM_THREADS="32", LX_THREADS="32", GTK_CSD="0",
               QT_QPA_PLATFORM="offscreen")
    env["PATH"] = f"{args.darktable.parent};{env['PATH']}"

    rows = []
    if args.skip_darktable and (args.out / "speed.json").is_file():
        rows = json.loads((args.out / "speed.json").read_text(encoding="utf-8"))
        print(f"reusing {len(rows)} darktable rows from {args.out / 'speed.json'}")
    else:
        for label in labels:
            if label in OURS_ONLY:
                # darktable has no LZW writer; record the gap instead of a file.
                rows.append({"format": label, "dt_bytes": None, "dt_seconds": None,
                             "dt_note": "darktable offers no LZW TIFF"})
                print(f"{label}: darktable has no LZW writer", flush=True)
                continue
            size, median, runs = darktable(args, args.source, xmp, label, env)
            rows.append({"format": label, "dt_bytes": size, "dt_seconds": median,
                         "dt_runs": runs})
            print(f"{label}: darktable {size} bytes, median {median:.3f} s, runs "
                  f"{[round(run, 3) for run in runs]}", flush=True)
        (args.out / "speed.json").write_text(json.dumps(rows, indent=1), encoding="utf-8")

    found, text = native(args, args.source, native_xmp, env)
    print(text.strip(), flush=True)
    summary = []
    for row in rows:
        label = row["format"]
        ours = found.get(FORMATS[label][2])
        if ours is None:
            print(f"{label}: native result missing", flush=True)
            continue
        if row["dt_bytes"] is None:
            summary.append({"format": label, "dt_bytes": None, "lx_bytes": ours["bytes"],
                            "size_ratio": None, "dt_seconds": None,
                            "lx_seconds": ours["seconds"], "time_ratio": None,
                            "note": row.get("dt_note")})
            print(f"{label}: ours {ours['bytes']} bytes in {ours['seconds']:.3f} s; "
                  f"no darktable reference", flush=True)
            continue
        entry = {
            "format": label,
            "dt_bytes": row["dt_bytes"],
            "lx_bytes": ours["bytes"],
            "size_ratio": ours["bytes"] / row["dt_bytes"],
            "dt_seconds": row["dt_seconds"],
            "lx_seconds": ours["seconds"],
            "time_ratio": ours["seconds"] / row["dt_seconds"],
        }
        summary.append(entry)
        verdict = "PASS" if entry["size_ratio"] <= 1.0 and entry["time_ratio"] <= 1.0 else "MISS"
        print(f"{label}: size {entry['size_ratio']:.3f}x, time {entry['time_ratio']:.3f}x "
              f"({entry['dt_seconds']:.3f} s dt, {entry['lx_seconds']:.3f} s ours) {verdict}",
              flush=True)
    (args.out / "summary.json").write_text(json.dumps(summary, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
