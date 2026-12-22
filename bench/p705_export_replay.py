"""Recreate missing P6-07 references and compare the Native Export matrix."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
import subprocess
from time import perf_counter

from make_xmp import BLEND, make_xmp, sharpen_params


FORMATS = {
    "jpeg": ("jpg", 14),
    "png8": ("png", 1),
    "png16": ("png", 1),
    "tiff8": ("tif", 1),
    "tiff16": ("tif", 1),
    "tiff32": ("tif", 2.0862e-6),
    "tiff32-2048": ("tif", 7.7486e-7),
}
HISTORICAL_REJECTS = {
    "009": "Out of bounds access in ByteStream",
    "013": "No decoder found. Sorry.",
    "036": "compressed RAF header check",
    "037": "compressed RAF header check",
    "080": "Leaf LJpeg not yet supported",
    "082": "Unsupported RawFormat: 6",
    "083": "Unsupported RawFormat: 6",
    "090": "No decoder found. Sorry.",
    "095": "Unsupported compression 32766",
    "098": "Unsupported photometric interpretation: 6",
}


def digest(path):
    if path.is_file():
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest()
    return None


def run(command, env, log):
    with log.open("wb") as stream:
        return subprocess.run(
            command, env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=590,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), check=False,
        ).returncode


def darktable(args, source, xmp, reference, scratch, fmt, env):
    settings = [
        "shortfile=FALSE", "compress=0", "bpp=8" if fmt == "tiff8" else "bpp=32",
    ]
    size = ["--width", "2048", "--height", "2048"] if fmt == "tiff32-2048" else []
    reference.parent.mkdir(parents=True, exist_ok=True)
    pending = reference.with_suffix(".pending.tif")
    pending.unlink(missing_ok=True)
    command = [
        args.darktable_cli, source.as_posix(), xmp.as_posix(), pending.as_posix(), "--hq", "true", "--icc-type", "LIN_REC2020",
        "--icc-intent", "RELATIVE_COLORIMETRIC", "--apply-custom-presets", "false", *size,
        "--core", "--configdir", (scratch / "config").as_posix(), "--cachedir", (scratch / "cache").as_posix(),
        "--library", ":memory:", "--threads", "1", "--conf", "write_sidecar_files=never", "--disable-opencl",
    ]
    for setting in settings:
        command += ["--conf", f"plugins/imageio/format/tiff/{setting}"]
    try:
        code = run(command, env, scratch / f"{fmt}-oracle.log")
        if code or not pending.is_file():
            raise RuntimeError(f"darktable Export {fmt} exited {code} without a reference at {reference}")
        pending.rename(reference)
    finally:
        pending.unlink(missing_ok=True)


def replay(args, entry, env):
    name = entry["name"]
    parts = PureWindowsPath(entry["source"]).parts
    source = args.corpus.joinpath(*parts[parts.index("fullcorpus") + 1:])
    sidecar = source.with_name(source.name + ".xmp")
    xmp = args.output / "oracle.xmp"
    native_xmp = args.output / "native.xmp"
    inputs = [source, sidecar, xmp, native_xmp]
    before = [digest(path) for path in inputs]
    if before[0] is None:
        raise FileNotFoundError(source)
    scratch = args.output / "cases" / name
    scratch.mkdir(parents=True, exist_ok=True)
    start = perf_counter()
    rows = []
    try:
        rejection = HISTORICAL_REJECTS.get(name[:3])
        expected = rejection is None
        native_log = scratch / "native.log"
        try:
            code = run(
                [args.examples / "export_fixture.exe", source, native_xmp, name, "--native"],
                dict(env, LX_EXPORT_ORACLE_DIR=str(scratch), LX_TEST_FORBID_DTBRIDGE="1"),
                native_log,
            )
        except subprocess.TimeoutExpired:
            code = 124
        loader_rejected = rejection is not None and (
            f'kind: RawDecoder, message: "{rejection}"'.encode() in native_log.read_bytes()
        )
        for fmt, (extension, ceiling) in FORMATS.items():
            filename = f"{name}.{extension}"
            reference = args.archive / "dt" / fmt / filename
            output = scratch / "lx" / fmt / filename
            regenerated = expected and not reference.is_file()
            if regenerated:
                reference = (args.output / "dt" if fmt == "tiff32-2048" else scratch / "dt") / fmt / filename
            try:
                if regenerated and not reference.is_file():
                    if fmt not in {"tiff8", "tiff32", "tiff32-2048"}:
                        raise RuntimeError(f"missing original P6-07 archive format {fmt}")
                    darktable(args, source, xmp, reference, scratch, fmt, env)
                row = dict(case=name, format=fmt, source_sha256=before[0], reference_sha256=digest(reference),
                           native_sha256=digest(output), regenerated=regenerated, native_exit=code)
                if expected and code == 0 and row["native_sha256"] and row["reference_sha256"]:
                    log = scratch / f"{fmt}-compare.log"
                    run([args.examples / "export_compare.exe", output, reference], env, log)
                    values = re.search(r"Differing RGB samples: (\d+)\. Maximum absolute error: (\S+)",
                                       log.read_text(encoding="utf-8"))
                    if values is None:
                        raise RuntimeError(f"missing comparison result in {log}")
                    row.update(different=int(values[1]), peak=float(values[2]), passed=float(values[2]) <= ceiling)
                    assert row["reference_sha256"] == digest(reference), f"Reference changed: {reference}"
                else:
                    row["passed"] = loader_rejected and code not in (0, 86, 124) and not row["native_sha256"]
                    row["historical_reject"] = not expected
                rows.append(row)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                rows.append(dict(case=name, format=fmt, source_sha256=before[0],
                                 regenerated=regenerated, passed=False, error=str(error)))
            finally:
                output.unlink(missing_ok=True)
                if regenerated and fmt != "tiff32-2048":
                    reference.unlink(missing_ok=True)
    finally:
        assert before == [digest(path) for path in inputs], f"Input changed: {source}"
    return name, rows, perf_counter() - start


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ["darktable-cli", "examples", "archive", "corpus", "output"]:
        parser.add_argument(f"--{argument}", type=Path, required=True)
    parser.add_argument("--case", action="append", default=[])
    parser.add_argument("--jobs", type=int, choices=[1, 2], default=1)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    xmp = args.output / "oracle.xmp"
    make_xmp(xmp, [("sharpen", 1, sharpen_params(radius=1.0, amount=0.35, threshold=0.5))])
    # The CLI accepts the historical blend record. The native fixture keeps
    # the P7-05 explicit-history variant without the disabled blend record.
    native_xmp = xmp.read_text().replace(f' darktable:blendop_version="14" darktable:blendop_params="{BLEND}"', "")
    (args.output / "native.xmp").write_text(native_xmp, encoding="utf-8")
    manifest = args.archive / "manifest.json"
    before = digest(manifest)
    entries = json.loads(manifest.read_text(encoding="utf-8-sig"))
    assert len(entries) == 100
    if args.case:
        entries = [entry for entry in entries if entry["name"][:3] in args.case]
        assert len(entries) == len(set(args.case)), "unknown Export case"
    env = dict(os.environ, OMP_NUM_THREADS="1", OMP_THREAD_LIMIT="1", OMP_DYNAMIC="FALSE",
               LX_THREADS=str(8 // args.jobs), LX_QUIET_CRASH="1", QT_QPA_PLATFORM="offscreen")
    failures = 0
    with (args.output / "comparison.jsonl").open("w", encoding="utf-8") as report:
        with ThreadPoolExecutor(max_workers=args.jobs) as pool:
            for index, (name, rows, seconds) in enumerate(pool.map(lambda entry: replay(args, entry, env), entries), 1):
                for row in rows:
                    report.write(json.dumps(row) + "\n")
                    failures += not row["passed"]
                report.flush()
                print(f"{index}/{len(entries)} {name} {seconds:.2f}s {sum(row['passed'] for row in rows)}/7", flush=True)
    assert before == digest(manifest), "Export manifest changed"
    if failures:
        raise SystemExit(f"{failures} Export checks failed")


if __name__ == "__main__":
    main()
