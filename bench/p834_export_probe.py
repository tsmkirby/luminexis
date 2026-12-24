"""P8-34: run darktable 5.6.2 and the native exporter over the same photos.

Generates one XMP edit, exports every requested format with both sides, checks
the source hash before and after, then reports the container/tag differences.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
sys.path.insert(0, str(REPO / "bench"))

from make_xmp import make_xmp, sharpen_params  # noqa: E402
from p834_export_tags import dump  # noqa: E402

CREATE_NO_WINDOW = 0x08000000

FORMATS = {
    "jpeg": ("jpg", ["jpeg/quality=95", "jpeg/subsample=1"]),
    "tiff8": ("tif", ["tiff/bpp=8", "tiff/compress=0", "tiff/shortfile=FALSE"]),
    "tiff16": ("tif", ["tiff/bpp=16", "tiff/compress=0", "tiff/pixelformat=FALSE",
                       "tiff/shortfile=FALSE"]),
    "tiff32": ("tif", ["tiff/bpp=32", "tiff/compress=0", "tiff/shortfile=FALSE"]),
    "png8": ("png", ["png/bpp=8"]),
    "png16": ("png", ["png/bpp=16"]),
}
MODES = {"all": "3003f", "none": "0"}


def digest(path):
    path = Path(path)
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def run(command, log, env, timeout=900):
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("wb") as stream:
        started = time.perf_counter()
        code = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=stream,
                              stderr=subprocess.STDOUT, timeout=timeout,
                              creationflags=CREATE_NO_WINDOW, check=False).returncode
    return code, time.perf_counter() - started


def darktable(args, source, xmp, fmt, mode, env):
    extension, options = FORMATS[fmt]
    output = args.scratch / "dt" / mode / fmt / f"{source.stem}.{extension}"
    output.parent.mkdir(parents=True, exist_ok=True)
    log = args.scratch / "logs" / f"dt-{source.stem}-{fmt}-{mode}.txt"
    if output.is_file() and log.is_file():
        return output, 0.0
    output.unlink(missing_ok=True)
    settings = [f"plugins/lighttable/export/metadata_flags={MODES[mode]}",
                "metadata/resolution=300", "write_sidecar_files=never"]
    settings.extend(f"plugins/imageio/format/{option}" for option in options)
    command = [str(args.darktable), source.as_posix(), xmp.as_posix(), output.as_posix(),
               "--hq", "true", "--icc-type", "LIN_REC2020",
               "--icc-intent", "RELATIVE_COLORIMETRIC", "--apply-custom-presets", "true",
               "--core", "--configdir", (args.scratch / "dtcfg").as_posix(),
               "--cachedir", (args.scratch / "dtcache").as_posix(),
               "--library", ":memory:", "--disable-opencl", "-d", "perf"]
    for setting in settings:
        command += ["--conf", setting]
    code, seconds = run(command, log, env)
    if code or not output.is_file():
        raise RuntimeError(f"darktable {fmt}/{mode} exited {code}: {log}")
    return output, seconds


def native(args, source, xmp, env):
    """One matrix run writes every format in all three metadata modes."""
    root = args.scratch / "lx" / source.stem
    root.mkdir(parents=True, exist_ok=True)
    command = [str(args.fixture), source.as_posix(), xmp.with_name("edit-native.xmp").as_posix(), source.stem,
               "--native", "--metadata-matrix"]
    log = args.scratch / "logs" / f"lx-{source.stem}.txt"
    environment = dict(env, LX_EXPORT_ORACLE_DIR=str(root), LX_TEST_FORBID_DTBRIDGE="1")
    code, seconds = run(command, log, environment)
    if code:
        raise RuntimeError(f"native fixture exited {code}: {log}")
    return root, seconds, log


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--darktable", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--source", action="append", default=[])
    parser.add_argument("--format", action="append", default=[])
    parser.add_argument("--mode", action="append", default=[])
    args = parser.parse_args()
    formats = args.format or list(FORMATS)
    modes = args.mode or list(MODES)
    args.scratch.mkdir(parents=True, exist_ok=True)
    args.out.mkdir(parents=True, exist_ok=True)
    xmp = args.scratch / "edit.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(1.0, 0.35, 0.5))])
    # The native history reader rejects the disabled blend record the CLI accepts,
    # as recorded in P7-05. Drop it for the native side only.
    native_xmp = args.scratch / "edit-native.xmp"
    native_xmp.write_text(
        xmp.read_text(encoding="utf-8").replace(
            ' darktable:blendop_version="14" darktable:blendop_params="'
            'gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="', ""),
        encoding="utf-8")
    env = dict(os.environ, OMP_NUM_THREADS="8", LX_THREADS="8", GTK_CSD="0",
               QT_QPA_PLATFORM="offscreen")
    env["PATH"] = f"{args.darktable.parent};{env['PATH']}"
    report = []
    for source in (Path(s) for s in args.source):
        watched = [source, Path(f"{source}.xmp"), source.with_suffix(".xmp")]
        before_watched = [digest(path) for path in watched]
        row_base = {"source": source.name, "source_sha256": before_watched[0]}
        try:
            native_root, lx_seconds, _ = native(args, source, xmp, env)
            native_error = None
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            native_root, lx_seconds, native_error = None, 0.0, str(error)
        for mode in modes:
            for fmt in formats:
                row = dict(row_base, format=fmt, mode=mode, lx_seconds=lx_seconds)
                if native_error:
                    row["lx_error"] = native_error
                reference, dt_seconds = None, 0.0
                try:
                    reference, dt_seconds = darktable(args, source, xmp, fmt, mode, env)
                    row["reference"] = dump(reference)
                    row["reference_path"] = str(reference)
                except (RuntimeError, subprocess.TimeoutExpired) as error:
                    row["dt_error"] = str(error)
                row["dt_seconds"] = dt_seconds
                if native_root is not None:
                    extension = FORMATS[fmt][0]
                    candidate = native_root / "lx" / mode / fmt / f"{source.stem}.{extension}"
                    if candidate.is_file():
                        row["candidate"] = dump(candidate)
                        row["candidate_path"] = str(candidate)
                    else:
                        row["lx_error"] = f"missing {candidate}"
                report.append(row)
                print(f"{source.name} {fmt} {mode}: dt={'ok' if reference else 'fail'} "
                      f"lx={'ok' if 'candidate' in row else 'fail'}", flush=True)
        if before_watched != [digest(path) for path in watched]:
            raise SystemExit(f"Source or sidecar changed: {source}")
    (args.out / "tags.json").write_text(json.dumps(report, indent=1), encoding="utf-8")
    print(f"wrote {args.out / 'tags.json'}")


if __name__ == "__main__":
    main()
