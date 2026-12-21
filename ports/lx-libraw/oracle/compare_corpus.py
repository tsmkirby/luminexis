"""Compare the shipped archives and a native dumper, with corpus integrity checks."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import struct
import subprocess
import sys
import time


CRATE = Path(__file__).resolve().parents[1]
WORK = CRATE / "target" / "p491"
UCRT = Path("C:/msys64/ucrt64/bin")
CORPUS = Path("C:/Dev/LUMINEXIS_data/corpus")
CR3_PROCESS = ("cr3-process-half", "cr3-process-ahd", "cr3-process-srgb", "cr3-process-dcb",
               "cr3-process-dcb-enhanced", "cr3-process-dht", "cr3-process-aahd")
X3F_PROCESS = ("x3f-process", "x3f-process-half", "x3f-process-srgb")
CORPUS_PROCESS = ("process-srgb", "process-ahd", "process-half")
PROCESS = (*CR3_PROCESS, *X3F_PROCESS, *CORPUS_PROCESS)
METADATA = ("tiff-metadata", "ciff-metadata", "pentax-metadata", "panasonic-metadata", "olympus-metadata",
            "exif-lens", "exif-capture", "phase-one-metadata", "x3f-metadata")
FLOAT_DNG = ("dng-float", "dng-float-int")


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def manifest_cases(root, families):
    for family in families:
        directory = root / family
        manifest = directory / "manifest.json"
        before = sha256(manifest)
        entries = json.loads(manifest.read_text(encoding="utf-8-sig"))
        if sha256(manifest) != before:
            raise ValueError(f"{manifest}: input manifest changed while reading")
        for item in entries:
            path = directory / item["file"]
            if path.resolve().parent != directory.resolve():
                raise ValueError(f"{manifest}: input outside its family directory: {path}")
            yield family, path, item["sha256"].lower()


def first_difference(left, right):
    with left.open("rb") as a, right.open("rb") as b:
        if a.readline() != b.readline():
            return "first line"
        while True:
            line = a.readline()
            other = b.readline()
            if line != other:
                return f"record {line.rstrip()!r} vs {other.rstrip()!r}"
            if not line:
                return "end of file"
            try:
                name, size_bytes = line.rstrip(b"\n").rsplit(b" ", 1)
                size = int(size_bytes)
            except ValueError:
                return f"text after first line: {line.rstrip()!r}"
            offset = 0
            while offset < size + 1:
                count = min(size + 1 - offset, 1 << 20)
                lhs, rhs = a.read(count), b.read(count)
                if lhs != rhs:
                    delta = next(
                        (index for index, (x, y) in enumerate(zip(lhs, rhs)) if x != y),
                        min(len(lhs), len(rhs)),
                    )
                    return f"{name.decode('ascii')} byte {offset + delta}"
                offset += count


def first_dht_pixel(left, right, *, stage=False):
    """Locate the first changed four-channel pixel between two DHT archive runs."""
    if left.stat().st_size != right.stat().st_size:
        raise ValueError("DHT archive changed dump length")
    with left.open("rb") as a, right.open("rb") as b:
        if stage:
            shape = a.read(20)
            if b.read(20) != shape:
                raise ValueError("DHT archive changed stage layout")
        else:
            for record in (b"CR3 process dht 1\n", b"result.shape 16\n"):
                if a.readline() != record or b.readline() != record:
                    raise ValueError("unexpected DHT archive header")
            shape = a.read(16)
            if b.read(16) != shape or a.readline() != b"\n" or b.readline() != b"\n":
                raise ValueError("DHT archive changed process layout")
        width, height = struct.unpack_from("<2I", shape)
        if not width or not height:
            raise ValueError("empty DHT archive raster")
        size = width * height * 8
        if stage:
            if left.stat().st_size != 20 + size:
                raise ValueError("invalid DHT stage dump length")
        else:
            record = f"result.pixels {size}\n".encode("ascii")
            if a.readline() != record or b.readline() != record:
                raise ValueError("unexpected DHT archive pixel record")
        for offset in range(0, size, 1 << 20):
            count = min(size - offset, 1 << 20)
            lhs, rhs = a.read(count), b.read(count)
            if len(lhs) != count or len(rhs) != count:
                raise ValueError("truncated DHT archive raster")
            if lhs != rhs:
                byte = next(i for i, (x, y) in enumerate(zip(lhs, rhs)) if x != y)
                pixel = byte // 8 * 8
                row, column = divmod((offset + pixel) // 8, width)
                return {"row": row, "column": column, "channel": byte % 8 // 2,
                        "raster_byte": offset + byte,
                        "one_worker": struct.unpack_from("<4H", lhs, pixel),
                        "eight_workers": struct.unpack_from("<4H", rhs, pixel)}
        raise ValueError("DHT archive dump changed without any changed pixels")


# This single fixture has a known write footprint in the shipped SMaL loader.
# No other sensor comparison ignores allocation contents.
SMAL_HOLE_FIXTURE = "3e37f92f7e5496c5f2b6db56e5b8840a4eb62b423759c03676031d9743b67648"


def smal_hole_projection(path, native):
    width, height = 96, 48
    header = b"Sensor smal_v9_load_raw() 96 48\npixels.u16x1 9216\n"
    dump = path.read_bytes()
    if not dump.startswith(header) or len(dump) != len(header) + width * height * 2 + 1 or dump[-1:] != b"\n":
        raise ValueError(f"invalid SMaL v9 hole fixture dump: {path}")
    pixels = bytearray(dump[len(header):-1])
    # smal_decode_segment skips columns 93 and 94 here. fill_holes
    # restores 93 and stops before column width - 2.
    for row in range(3, height, 8):
        for hole_row in (row, row + 2):
            sample = hole_row * width + 94
            pair = slice(2 * sample, 2 * sample + 2)
            if native and pixels[pair] != b"\0\0":
                raise ValueError(f"{path}: expected zero at SMaL sample ({hole_row}, 94)")
            pixels[pair] = b"\0\0"
    return pixels


def stages(path, signature=b"LXLIBRAW 1\n"):
    result = {}
    with path.open("rb") as source:
        if source.readline() != signature:
            raise ValueError(f"invalid full dump: {path}")
        while header := source.readline():
            name, size_bytes = header.rstrip(b"\n").rsplit(b" ", 1)
            size = int(size_bytes)
            if name.startswith(b"status."):
                if size != 4:
                    raise ValueError(f"invalid stage status: {name!r}")
                result[name.decode("ascii")] = struct.unpack("<i", source.read(size))[0]
            else:
                source.seek(size, 1)
            if source.read(1) != b"\n":
                raise ValueError(f"truncated record in {path}: {name!r}")
    return result


def crx_track_difference(left, right):
    with left.open("rb") as a, right.open("rb") as b:
        while True:
            line = a.readline()
            other = b.readline()
            if line != other:
                return f"{line.rstrip()!r} vs {other.rstrip()!r}"
            if not line:
                return "end of file"
            if line.startswith(b"qp "):
                _, width, height = line.split()
                length = 4 * int(width) * int(height) + 1
                lhs, rhs = a.read(length), b.read(length)
                if lhs != rhs:
                    unequal = next((i for i, (x, y) in enumerate(zip(lhs, rhs)) if x != y),
                                   min(len(lhs), len(rhs)))
                    return f"{line.rstrip()!r} byte {unequal}"


def run_dumper(executable, mode, photo, out, workers, shot_select):
    env = {**os.environ, "PATH": str(UCRT) + os.pathsep + os.environ.get("PATH", ""),
           "OMP_NUM_THREADS": str(workers), "OMP_DYNAMIC": "FALSE"}
    out.unlink(missing_ok=True)
    start = time.perf_counter()
    try:
        result = subprocess.run(
            [str(executable), mode, str(photo), str(out), str(workers), str(shot_select)],
            env=env, capture_output=True, text=True, timeout=600, check=True,
        )
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"killed {executable.name} after 600 s on {photo}") from error
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"{executable.name} exited {error.returncode}: {error.stderr.strip()}") from error
    elapsed = time.perf_counter() - start
    if not out.is_file() or out.stat().st_size == 0:
        raise RuntimeError(f"{executable.name} produced no dump")
    timings = {}
    if mode in ("full", "crx-mosaic", "x3f-pixels", "dng-sensor", *FLOAT_DNG, "sensor", *PROCESS) and result.stdout.strip():
        values = list(map(float, result.stdout.split()))
        names = ("open", "unpack") if mode in ("crx-mosaic", "dng-sensor", *FLOAT_DNG, "sensor") else ("open", "unpack", "raw2image")
        if mode in PROCESS:
            names = ("open", "unpack", "process")
        timings = dict(zip(names, values, strict=True))
    return {"sha256": sha256(out), "wall": elapsed, "stages_seconds": timings}


def verify_raw2image(program, baseline, workers):
    try:
        result = subprocess.run(
            [str(program), str(baseline), str(workers)],
            capture_output=True, text=True, timeout=600, check=True,
        )
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"killed {program.name} after 600 s on {baseline}") from error
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"{program.name} exited {error.returncode}: {error.stderr.strip()}") from error
    return float(result.stdout)


def compare_case(args, photo, expected_hash, folder, dumpers):
    before = sha256(photo)
    if before != expected_hash:
        raise ValueError(f"SHA-256 before decode {before}, expected {expected_hash}")
    folder.mkdir(parents=True, exist_ok=True)
    runs = {}
    differences = []
    archive_worker_differences = {}
    raw2image = {}
    smal_holes = args.mode == "sensor" and before == SMAL_HOLE_FIXTURE
    projections = {}
    matched = False
    reference = f"{dumpers[0][0]}-1"
    reference_path = folder / f"{reference}.lxlibraw"
    try:
        for label, program in dumpers:
            one = f"{label}-1"
            one_path = folder / f"{one}.lxlibraw"
            dht_oracle = args.mode == "cr3-process-dht" and label in ("raw", "raw_r")
            for workers in args.workers:
                key = f"{label}-{workers}"
                out = folder / f"{key}.lxlibraw"
                run = run_dumper(program, args.mode, photo, out, workers, args.shot_select)
                runs[key] = run
                if smal_holes:
                    projections[key] = smal_hole_projection(out, label == "native")
                    run["defined_projection_sha256"] = hashlib.sha256(projections[key]).hexdigest()
                    if projections[key] != projections[reference]:
                        offset = next(i for i, (x, y) in enumerate(zip(projections[key], projections[reference])) if x != y)
                        differences.append(f"{key}: pixels.u16x1 byte {offset}")
                elif workers == 8 and (dht_oracle or args.audit_archive_workers):
                    if run["sha256"] != runs[one]["sha256"]:
                        diff = first_dht_pixel if dht_oracle else first_difference
                        archive_worker_differences[key] = diff(one_path, out)
                elif run["sha256"] != runs[reference]["sha256"]:
                    diff = crx_track_difference if args.mode == "crx-track" else first_difference
                    differences.append(f"{key}: {diff(reference_path, out)}")
                if args.discard_failed_dumps and key not in (one, reference):
                    out.unlink()
            if args.discard_failed_dumps and one != reference:
                one_path.unlink()
        if args.mode == "full":
            status = stages(reference_path)
            if args.x3f_oracle:
                required = ("status.open", "status.unpack", "status.raw2image", "status.thumbnail")
                if any(status.get(stage) != 0 for stage in required):
                    differences.append(f"expected X3F success at {required}: {status}")
            if args.raw2image_probe:
                for workers in (1, 8):
                    raw2image[str(workers)] = verify_raw2image(
                        args.raw2image_probe, reference_path, workers,
                    )
        elif args.mode == "x3f-pixels":
            status = stages(reference_path, b"X3F pixels 1\n")
            expected = {"status.open": 0, "status.unpack": 0,
                        "status.raw2image": 0, "status.thumbnail": 0}
            if status != expected:
                differences.append(f"unexpected X3F statuses: {status}")
        elif args.mode == "cr3-import":
            status = stages(folder / "raw-1.lxlibraw", b"CR3 import 1\n")
            expected = {"status.open": 0, "status.unpack": 0,
                        "status.raw2image": 0, "status.raw2image_half": 0, "status.oriented_sizes": 0}
            if status != expected and not (
                args.expect_shot_rejections and status == {"status.open": 0, "status.unpack": -3}
            ):
                differences.append(f"unexpected CR3 import statuses: {status}")
        elif args.mode == "crx-track":
            with (folder / "raw-1.lxlibraw").open("rb") as archive:
                projection = archive.readline().decode("ascii").strip()
                finished = False
                if projection.startswith("track "):
                    archive.seek(-len(b"crx end\n"), os.SEEK_END)
                    finished = archive.read() == b"crx end\n"
            status = {"crx-track": projection}
            if not projection.startswith("track ") or not finished:
                differences.append("oracle did not select a CRX track")
        elif args.mode == "crx-mosaic":
            with (folder / "raw-1.lxlibraw").open("rb") as archive:
                projection = archive.readline().decode("ascii").strip()
            status = {"crx-mosaic": projection}
            if not projection.startswith("CRX mosaic ") and not (
                args.expect_shot_rejections and projection == "CRX unpack status -3"
            ):
                differences.append("oracle did not produce a CRX mosaic")
        elif args.mode == "dng-sensor":
            with reference_path.open("rb") as archive:
                projection = archive.readline().decode("ascii").strip()
            status = {"dng-sensor": projection}
            if not projection.startswith(("DNG packed ", "DNG lossless-jpeg ")):
                differences.append("unexpected DNG projection")
        elif args.mode in METADATA:
            with reference_path.open("rb") as archive:
                status = {"metadata": archive.readline().decode("ascii").strip()}
            prefix = args.mode.split("-")[0].upper()
            expected = "EXIF lens 1" if args.mode == "exif-lens" else prefix + " metadata 1"
            if args.mode == "phase-one-metadata":
                expected = "Phase One metadata 1"
            if args.mode == "exif-capture":
                expected = "EXIF capture 1"
            if status != {"metadata": expected}:
                differences.append(f"unexpected {args.mode} projection")
        elif args.mode == "maker-notes":
            status = stages(reference_path, b"LibRaw maker notes 1\n")
        elif args.mode in CORPUS_PROCESS:
            status = stages(reference_path, b"LibRaw process 1\n")
            if status.get("status.process") == 0:
                with reference_path.open("rb") as archive:
                    archive.readline()
                    for _ in range(3):
                        archive.readline()
                        archive.read(5)  # Signed status and record terminator.
                    if archive.readline() != b"result.shape 16\n":
                        raise ValueError("successful process result has no shape")
                    width, height, colors, cfa = struct.unpack("<4I", archive.read(16))
                    if (not width or not height or not 1 <= colors <= 4 or
                            archive.read(1) != b"\n" or
                            archive.readline() != f"result.pixels {width * height * 8}\n".encode("ascii")):
                        raise ValueError("invalid process result raster")
                status.update(process_width=width, process_height=height, colors=colors, cfa=cfa)
        elif args.mode in (*CR3_PROCESS, *X3F_PROCESS):
            kind = args.mode.rsplit("-", 1)[-1]
            x3f = args.mode in X3F_PROCESS
            expected = b"X3F process 1\n" if x3f else f"CR3 process {kind} 1\n".encode("ascii")
            with reference_path.open("rb") as archive:
                signature, shape_record = archive.readline(), archive.readline()
                width, height, colors, cfa = struct.unpack("<4I", archive.read(16))
                pixels = archive.readline(), archive.readline()
                if (signature, shape_record, pixels) != (
                    expected, b"result.shape 16\n",
                    (b"\n", f"result.pixels {width * height * 8}\n".encode("ascii")),
                ) or not width or not height or colors != 3 or ((cfa == 0) != (x3f or kind == "half")):
                    differences.append(f"unexpected {args.mode} processing projection")
            status = {"process_width": width, "process_height": height}
        elif args.mode in ("sensor", *FLOAT_DNG):
            with reference_path.open("rb") as archive:
                projection = archive.readline().decode("ascii").strip()
                pixel_record = archive.readline().decode("ascii").strip()
            status = {"sensor": projection, "pixels": pixel_record}
            if smal_holes:
                status.update(defined_samples=4596, undefined_samples=12)
            if args.mode in FLOAT_DNG:
                pixel_type = "pixels.f32x" if args.mode == "dng-float" else "pixels.u16x"
                if not projection.startswith(("Sensor uncompressed_fp_dng_load_raw() ", "Sensor deflate_dng_load_raw() ")) or not pixel_record.startswith(pixel_type):
                    differences.append("unexpected DNG float projection")
            elif projection == "Sensor open status -2" and not pixel_record:
                if photo.name not in args.expect_sensor_open_unsupported:
                    differences.append("unexpected unsupported sensor input")
            elif photo.name in args.expect_sensor_open_unsupported:
                differences.append("expected unsupported sensor input")
            elif projection == "Sensor unpack status -2" and not pixel_record:
                if photo.name not in args.expect_sensor_unpack_unsupported:
                    differences.append("unexpected unsupported sensor unpack")
            elif photo.name in args.expect_sensor_unpack_unsupported:
                differences.append("expected unsupported sensor unpack")
            elif not projection.startswith("Sensor ") or not pixel_record.startswith("pixels."):
                differences.append("unexpected sensor projection")
        else:
            with (folder / "raw-1.lxlibraw").open("rb") as archive:
                if archive.readline() != b"CR3 previews 1\n":
                    differences.append("oracle did not produce a preview projection")
                previews = {}
                while header := archive.readline():
                    name, size = header.rstrip(b"\n").rsplit(b" ", 1)
                    if name.startswith(b"preview."):
                        previews[name.decode("ascii")] = int(size)
                    archive.seek(int(size) + 1, os.SEEK_CUR)
            status = {"cr3-previews": previews}
        matched = not differences
        return {"status": status, "runs": runs, "differences": differences,
                "archive_worker_differences": archive_worker_differences,
                "native_raw2image_seconds": raw2image}
    finally:
        after = sha256(photo)
        if before != after:
            raise ValueError(f"SHA-256 after decode {after}, expected {before}")
        if not args.keep_dumps and (matched or args.discard_failed_dumps):
            for label, _ in dumpers:
                for workers in args.workers:
                    (folder / f"{label}-{workers}.lxlibraw").unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("full", "crx-track", "crx-mosaic", "cr3-previews", "cr3-import", "x3f-pixels", "dng-sensor", *FLOAT_DNG, "sensor", "maker-notes", *METADATA, *PROCESS))
    parser.add_argument("families", nargs="+", help="manifest directories relative to --corpus")
    parser.add_argument("--corpus", type=Path, default=CORPUS)
    parser.add_argument("--extension", help="file extension for a format in a mixed manifest, e.g. .mrw")
    parser.add_argument("--file", action="append", default=[], help="exact manifest filename, repeatable")
    parser.add_argument("--native", type=Path, help="native dumper with the same command-line protocol")
    parser.add_argument("--archive-dir", type=Path, default=WORK, help="directory containing built archive probes")
    parser.add_argument("--work-directory", type=Path, default=WORK, help="base directory for reports and temporary projections")
    parser.add_argument("--oracle-only", action="store_true", help="compare the selected oracle runs without a native dumper")
    parser.add_argument("--audit-archive-workers", action="store_true",
                        help="measure whole-corpus archive worker differences alongside the one-worker reference agreement")
    parser.add_argument("--x3f-oracle", action="store_true",
                        help="use the X3F-enabled archive and require successful full stages")
    parser.add_argument("--raw2image-probe", type=Path, help="verify native Bayer copy from a CR3 oracle dump")
    parser.add_argument("--shot-select", type=int, default=0)
    parser.add_argument("--expect-shot-rejections", type=int, default=0,
                        help="require this exact number of -3 unpack results in crx-mosaic mode")
    parser.add_argument("--expect-sensor-open-unsupported", action="append", default=[],
                        help="sensor filename that must return -2 at open, repeatable")
    parser.add_argument("--expect-sensor-unpack-unsupported", action="append", default=[],
                        help="sensor filename that must return -2 at unpack after successful open, repeatable")
    storage = parser.add_mutually_exclusive_group()
    storage.add_argument("--keep-dumps", action="store_true")
    storage.add_argument("--discard-failed-dumps", action="store_true",
                         help="remove dumps after comparison even on failures, retaining the JSON report")
    args = parser.parse_args()
    args.workers = (1, 8, 16) if args.mode == "crx-mosaic" else (1, 8)
    if bool(args.native) == args.oracle_only:
        parser.error("pass exactly one of --native or --oracle-only")
    if args.audit_archive_workers and (not args.oracle_only or args.mode not in CORPUS_PROCESS):
        parser.error("--audit-archive-workers requires an oracle-only whole-corpus process mode")
    if args.x3f_oracle and args.mode not in ("full", "x3f-pixels", "maker-notes", "exif-capture", "x3f-metadata", *X3F_PROCESS, *CORPUS_PROCESS):
        parser.error("--x3f-oracle requires full, maker-notes, or a compatible process/pixel mode")
    if args.mode in ("x3f-pixels", "x3f-metadata", *X3F_PROCESS) and not args.x3f_oracle:
        parser.error(f"{args.mode} requires --x3f-oracle")
    if args.raw2image_probe:
        args.raw2image_probe = args.raw2image_probe.resolve()
        if args.mode != "full" or not args.raw2image_probe.is_file():
            parser.error("--raw2image-probe requires full mode and a built probe")
    if not 0 <= args.shot_select <= 0xffffffff:
        parser.error("--shot-select must be an unsigned 32-bit value")
    if args.mode in ("dng-sensor", *FLOAT_DNG, *METADATA) and args.shot_select != 0:
        parser.error(f"{args.mode} supports only the default shot")
    if args.expect_shot_rejections < 0 or (args.expect_shot_rejections and args.mode not in ("crx-mosaic", "cr3-import")):
        parser.error("--expect-shot-rejections requires a CR3 pixel mode and a nonnegative count")
    cases = list(manifest_cases(args.corpus, args.families))
    if args.extension:
        if not args.extension.startswith(".") or not args.extension[1:].isascii() or not args.extension[1:].isalnum():
            parser.error("--extension must be a dot followed by ASCII letters or digits")
        args.extension = args.extension.lower()
        cases = [case for case in cases if case[1].suffix.lower() == args.extension]
    if args.file:
        names = set(args.file)
        if not names <= {case[1].name for case in cases}:
            parser.error("--file must name a selected manifest input")
        cases = [case for case in cases if case[1].name in names]
    if not cases:
        parser.error("no manifest inputs")
    open_unsupported = set(args.expect_sensor_open_unsupported)
    unpack_unsupported = set(args.expect_sensor_unpack_unsupported)
    if open_unsupported & unpack_unsupported:
        parser.error("a sensor input can fail at only one stage")
    expected_unsupported = open_unsupported | unpack_unsupported
    if expected_unsupported and (
        args.mode != "sensor"
        or not expected_unsupported <= {photo.name for _, photo, _ in cases}
    ):
        parser.error("expected unsupported results require selected sensor filenames")
    archive_dir = args.archive_dir.resolve()
    dumpers = [("raw", archive_dir / "raw-dump.exe"), ("raw_r", archive_dir / "raw_r-dump.exe")]
    if args.x3f_oracle:
        dumpers = [("raw-x3f", archive_dir / "raw-x3f-dump.exe")]
    if args.native:
        dumpers.append(("native", args.native.resolve()))
    for _, program in dumpers:
        if not program.is_file():
            parser.error(f"missing dumper: {program}")

    scope = "archives" if args.oracle_only else "native"
    if args.audit_archive_workers:
        scope += "-worker-audit"
    if args.x3f_oracle:
        scope += "-x3f-enabled"
    if args.raw2image_probe:
        scope += "-raw2image"
    corpus_suffix = "" if args.corpus.resolve() == CORPUS.resolve() else f"-{args.corpus.resolve().name}"
    if args.extension:
        corpus_suffix += f"-{args.extension[1:]}"
    work = args.work_directory / f"{args.mode}-{scope}-shot{args.shot_select}{corpus_suffix}"
    work.mkdir(parents=True, exist_ok=True)
    results = []
    failures = 0
    for index, (family, photo, digest) in enumerate(cases, 1):
        folder = work / f"{index:04d}"
        try:
            result = compare_case(args, photo, digest, folder, dumpers)
        except (OSError, ValueError, RuntimeError) as error:
            result = {"differences": [str(error)]}
        results.append({"family": family, "file": photo.name, "input_sha256": digest, **result})
        differences = result["differences"]
        failures += bool(differences)
        print(f"{index}/{len(cases)} {photo.name} {'; '.join(differences) or 'match'}", flush=True)
    report = work / "report.json"
    report.write_text(json.dumps(results, indent=2), encoding="utf-8")
    rejected = sum(entry.get("status", {}).get("crx-mosaic") == "CRX unpack status -3"
                   or (args.mode == "cr3-import" and entry.get("status", {}).get("status.unpack") == -3)
                   for entry in results)
    rejection_count_mismatch = rejected != args.expect_shot_rejections
    if rejection_count_mismatch:
        print(f"shot rejections: {rejected}, expected {args.expect_shot_rejections}")
    for label, _ in dumpers:
        for workers in args.workers:
            runs = [entry["runs"][f"{label}-{workers}"] for entry in results if "runs" in entry]
            if runs:
                print(f"{label}-{workers} median process wall {statistics.median(r['wall'] for r in runs):.6f}s")
                successful = [entry["runs"][f"{label}-{workers}"]["stages_seconds"]["unpack"]
                              for entry in results
                              if entry.get("status", {}).get("crx-mosaic", "").startswith("CRX mosaic ")]
                if successful:
                    print(f"{label}-{workers} median CRX unpack {statistics.median(successful) * 1000:.2f} ms")
    print(f"{len(cases) - failures}/{len(cases)} matched ({scope}, {args.mode}); {report}")
    if args.audit_archive_workers or args.mode == "cr3-process-dht":
        changed = sum(bool(entry.get("archive_worker_differences")) for entry in results)
        print(f"archive one-vs-eight differences on {changed}/{len(cases)} inputs")
    return int(failures != 0 or rejection_count_mismatch)


if __name__ == "__main__":
    sys.exit(main())
