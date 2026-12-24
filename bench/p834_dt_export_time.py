"""P8-34: darktable's own encode time for the export formats we compare.

`darktable-cli -d perf` reports each pixelpipe's start and end; the difference
between the export pixelpipe's end and its last imageio step is the time spent
encoding and writing the file. This prints those lines so the result document can
quote the reference's own figure rather than a whole-process wall time.

Usage: p834_dt_export_time.py --darktable ... --source ... --out ...
"""

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
sys.path.insert(0, str(REPO / "bench"))

from make_xmp import make_xmp, sharpen_params  # noqa: E402

CREATE_NO_WINDOW = 0x08000000

FORMATS = {
    "png8": ("png", ["png/bpp=8"]),
    "png16": ("png", ["png/bpp=16"]),
    "tiff8-deflate": ("tif", ["tiff/bpp=8", "tiff/compress=1", "tiff/compresslevel=6",
                              "tiff/shortfile=FALSE"]),
    "tiff16-deflate": ("tif", ["tiff/bpp=16", "tiff/compress=1", "tiff/compresslevel=6",
                               "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"]),
    "tiff8-deflate-predictor": ("tif", ["tiff/bpp=8", "tiff/compress=2", "tiff/compresslevel=6",
                                        "tiff/shortfile=FALSE"]),
    "tiff16-deflate-predictor": ("tif", ["tiff/bpp=16", "tiff/compress=2", "tiff/compresslevel=6",
                                         "tiff/pixelformat=FALSE", "tiff/shortfile=FALSE"]),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--format", action="append", default=[])
    args = parser.parse_args()
    args.scratch.mkdir(parents=True, exist_ok=True)
    xmp = args.scratch / "edit.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
    env = dict(os.environ, OMP_NUM_THREADS="32", GTK_CSD="0", QT_QPA_PLATFORM="offscreen")
    env["PATH"] = f"{args.darktable.parent};{env['PATH']}"
    for label in args.format or list(FORMATS):
        extension, options = FORMATS[label]
        out = args.scratch / "dt" / f"{label}.{extension}"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.unlink(missing_ok=True)
        command = [str(args.darktable), args.source.as_posix(), xmp.as_posix(), out.as_posix(),
                   "--hq", "true", "--icc-type", "LIN_REC2020",
                   "--icc-intent", "RELATIVE_COLORIMETRIC", "--apply-custom-presets", "true",
                   "--core", "--configdir", (args.scratch / "dtcfg").as_posix(),
                   "--cachedir", (args.scratch / "dtcache").as_posix(),
                   "--library", ":memory:", "--disable-opencl", "-d", "perf"]
        for setting in ["plugins/lighttable/export/metadata_flags=0", "metadata/resolution=300",
                        "write_sidecar_files=never"] + [
                            f"plugins/imageio/format/{option}" for option in options]:
            command += ["--conf", setting]
        started = time.perf_counter()
        result = subprocess.run(command, env=env, stdin=subprocess.DEVNULL,
                                capture_output=True, creationflags=CREATE_NO_WINDOW, check=False)
        wall = time.perf_counter() - started
        text = (result.stdout + result.stderr).decode("utf-8", "replace")
        size = out.stat().st_size if out.is_file() else 0
        print(f"=== {label}: {size} bytes")
        # The last `[export] processed` stamp is when the pixelpipe handed the
        # frame to the encoder; everything after it is encode plus write.
        stamps = [float(match.group(1)) for match in
                  (re.match(r"\s*([\d.]+) \[dev_pixelpipe\] took .*\[export\] processed", line)
                   for line in text.splitlines()) if match]
        if stamps and wall:
            print(f"    encode+write {wall - stamps[-1]:.3f} s "
                  f"(wall {wall:.3f} s, last stage {stamps[-1]:.3f} s)")


if __name__ == "__main__":
    main()
