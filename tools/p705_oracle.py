"""Capture P7-05 frames and module traces with the shipped darktable objects."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess

from p705_probe import PHOTO_SUFFIXES, read_capture, snapshot


ROOT = Path(__file__).resolve().parents[1]
WORK = Path(os.environ.get("P705_ORACLE_WORK", ROOT / "target/p705/oracle"))
S4 = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build")
UCRT = Path("C:/msys64/ucrt64/bin")
APP = ROOT / "target/p705/build/debug/lx-app.exe"
BRIDGE = ROOT / "luminexis/crates/lx-dtbridge/c"


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise RuntimeError(f"expected one shim anchor: {old}")
    return source.replace(old, new)


def build(runtime_output):
    WORK.mkdir(parents=True, exist_ok=True)
    compiler_tmp = WORK / "tmp"
    compiler_tmp.mkdir(exist_ok=True)
    runtime = ROOT / "luminexis/runtime/darktable"
    pinned = S4 / "install/bin/libdarktable.dll"
    with pinned.open("rb") as source:
        shipped_hash = hashlib.file_digest(source, "sha256").hexdigest()
    staged = runtime / "bin/libdarktable.dll"
    with staged.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != shipped_hash:
            raise RuntimeError("staged darktable DLL differs from S4")
    for part in ("bin", "lib", "share"):
        shutil.copytree(runtime / part, runtime_output / part, dirs_exist_ok=True,
                        ignore=shutil.ignore_patterns("dtbridge.dll*"))

    generated = (BRIDGE / "dtbridge.c").read_text(encoding="utf-8")
    generated = replace_once(generated, "static int g_inited = 0;",
                             '#include "p705_oracle.c"\nstatic int g_inited = 0;')
    generated = replace_once(generated, "static char *args[20];", "static char *args[22];")
    generated = replace_once(
        generated,
        '  args[n++] = "--conf"; args[n++] = "opencl=FALSE";\n'
        '  args[n++] = "--disable-opencl";',
        '  const gboolean opencl = g_getenv("P705_OPENCL") != NULL;\n'
        '  args[n++] = "--conf"; args[n++] = opencl ? "opencl=TRUE" : "opencl=FALSE";\n'
        '  if(opencl) { args[n++] = "-d"; args[n++] = "opencl"; }\n'
        '  else args[n++] = "--disable-opencl";\n'
        '  args[n++] = "--threads"; args[n++] = (char *)g_getenv("OMP_NUM_THREADS");',
    )
    generated = replace_once(
        generated, "  g_inited = 1;",
        '  fprintf(stderr, "P705_THREADS\\t%d\\t%d\\t%d\\n", darktable.num_openmp_threads,\n'
        "          omp_get_max_threads(), omp_get_thread_limit());\n"
        '  if(g_getenv("P705_DETAIL")) darktable.unmuted |= DT_DEBUG_PIPE;\n'
        "  p705_install_hooks();\n  g_inited = 1;",
    )
    generated = replace_once(
        generated,
        "  return render_filter(id, max_w, max_h, filter, max_w <= 0 && max_h <= 0,\n"
        "                       FALSE, 0.0, out_ptr, out_len, out_w, out_h);",
        '  p705_phase = "full"; p705_attempt = p705_full;\n'
        "  const int result = render_filter(id, max_w, max_h, filter, max_w <= 0 && max_h <= 0,\n"
        "                                   FALSE, 0.0, out_ptr, out_len, out_w, out_h);\n"
        "  p705_phase = NULL;\n"
        '  return result ? result : p705_save("full", p705_full++, out_ptr, *out_w, *out_h);',
    )
    generated = replace_once(
        generated, "  const gboolean err = dt_dev_pixelpipe_process_no_gamma",
        '  p705_phase = "fit"; p705_attempt = p705_fit;\n'
        "  const gboolean err = dt_dev_pixelpipe_process_no_gamma",
    )
    generated = replace_once(
        generated, "  g_prev_rev = revision;\n  return 0;",
        '  g_prev_rev = revision;\n'
        '  return p705_save("fit", p705_fit++, out_ptr, *out_w, *out_h);',
    )
    generated = replace_once(
        generated, "  if(finalscale) finalscale->enabled = TRUE;",
        "  p705_phase = NULL;\n  if(finalscale) finalscale->enabled = TRUE;",
    )
    generated = replace_once(
        generated,
        "  g_exact_export = TRUE;\n"
        "  const int result = render_filter(id, max_w, max_h, NULL, TRUE, upscale != 0,\n"
        "                                   scale, out_ptr, out_len, out_w, out_h);\n"
        "  g_exact_export = FALSE;",
        '  p705_phase = max_w > 0 ? "export-resized" : "export-original";\n'
        "  p705_attempt = p705_full++;\n"
        "  g_exact_export = TRUE;\n"
        "  const int result = render_filter(id, max_w, max_h, NULL, TRUE, upscale != 0,\n"
        "                                   scale, out_ptr, out_len, out_w, out_h);\n"
        "  g_exact_export = FALSE;\n"
        "  p705_phase = NULL;",
    )
    source = WORK / "oracle_shim.c"
    source.write_text(generated, encoding="utf-8")

    environment = dict(os.environ, PATH=f"{UCRT};{os.environ['PATH']}")
    def pkg(option, names):
        return subprocess.check_output([UCRT / "pkg-config.exe", option, *names.split()],
                                       env=environment, text=True, timeout=590).split()

    src = S4 / "src/src"
    headers = [S4 / "build/bin", src, src / "external/LuaAutoC",
               src / "external/whereami/src", BRIDGE, ROOT / "tools"]
    includes = [f"-I{header.as_posix()}" for header in headers]
    includes += ["-isystem", str(src / "external"), "-isystem", str(src / "external/OpenCL"),
                 "-isystem", str(UCRT.parent / "include/GraphicsMagick")]
    packages = ("gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 "
                "libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl "
                "libjpeg libtiff-4 exiv2 libraw")
    flags = pkg("--cflags", packages)
    libs = pkg("--libs", "glib-2.0 gobject-2.0 gmodule-2.0 exiv2")
    compiler_env = dict(environment, TMP=str(compiler_tmp), TEMP=str(compiler_tmp),
                        TMPDIR=str(compiler_tmp))
    exif = WORK / "export_exif.o"
    subprocess.run([UCRT / "g++.exe", "-std=c++17", "-O2", "-c", *pkg("--cflags", "exiv2"),
                    BRIDGE / "export_exif.cc", "-o", exif],
                   env=compiler_env, check=True, timeout=590)
    subprocess.run([UCRT / "gcc.exe", "-DHAVE_CONFIG_H", "-DHAVE_OPENCL", "-DUSE_LUA",
                    "-D_USE_MATH_DEFINES", "-D__USE_MINGW_ANSI_STDIO=1",
                    "-DGDK_DISABLE_DEPRECATED", "-std=gnu99", "-O2", "-shared", "-fopenmp",
                    *includes, *flags, source, exif, "-o", runtime_output / "bin/dtbridge.dll",
                    pinned, *libs, "-lstdc++"], env=compiler_env, check=True, timeout=590)
    print(f"S4 SHA-256 {shipped_hash}")


def capture(photo, folder, args):
    folder.mkdir(parents=True)
    frame_mode = "full-first" if getattr(args, "full_first", False) else "warm" if args.warm else "stock" if args.stock else "all"
    environment = dict(os.environ, LX_PIPELINE="bridge", LX_RUNTIME=str(args.runtime),
                       LX_DATA=str(folder), LX_THREADS=str(args.workers),
                       OMP_NUM_THREADS=str(args.workers), OMP_THREAD_LIMIT=str(args.workers),
                       OMP_DYNAMIC="FALSE",
                       LX_PIPELINE_PROBE_FRAMES=frame_mode)
    for name in ("P705_FRAME_DIR", "P705_TRACE", "P705_SERIAL_MODULE", "P705_DETAIL", "P705_OPENCL",
                 "P705_SEED_DEMOSAIC", "P705_SPLIT_DEMOSAIC"):
        environment.pop(name, None)
    environment.pop("LX_PIPELINE_PROBE_XMP", None)
    if args.xmp is not None:
        environment["LX_PIPELINE_PROBE_XMP"] = str(args.xmp.resolve())
    if args.save:
        environment["P705_FRAME_DIR"] = str(folder)
    if args.trace:
        environment["P705_TRACE"] = "1"
    if args.detail:
        environment["P705_DETAIL"] = "1"
    if args.opencl:
        environment["P705_OPENCL"] = "1"
    if args.seed_demosaic:
        environment["P705_SEED_DEMOSAIC"] = "1"
    if args.split_demosaic:
        environment["P705_SPLIT_DEMOSAIC"] = "1"
    if args.serial_module:
        environment["P705_SERIAL_MODULE"] = args.serial_module
    inputs = [photo] if args.xmp is None else [photo, args.xmp.resolve()]
    before = snapshot(inputs, folder / "before.json")
    try:
        with (folder / "capture.tsv").open("wb") as stdout, (folder / "stderr.txt").open("wb") as stderr:
            with subprocess.Popen([APP, "--pipeline-probe", photo], env=environment,
                                  stdout=stdout, stderr=stderr,
                                  creationflags=subprocess.CREATE_NO_WINDOW) as process:
                try:
                    code = process.wait(timeout=590)
                except subprocess.TimeoutExpired:
                    subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                   check=False, timeout=10, capture_output=True)
                    if process.poll() is None:
                        process.kill()
                    process.wait()
                    raise RuntimeError(f"{photo} exceeded 590 seconds")
    finally:
        if before != snapshot(inputs, folder / "after.json"):
            raise RuntimeError(f"source bytes changed: {photo}")
    diagnostics = (folder / "stderr.txt").read_text(encoding="utf-8", errors="replace")
    team = "\t".join(["P705_THREADS", *([str(args.workers)] * 3)])
    if code or team not in diagnostics.splitlines() or "P705_FRAME_WRITE_ERROR" in diagnostics:
        raise RuntimeError(f"capture failed: {folder / 'stderr.txt'}")
    _, errors, frames = read_capture(folder / "capture.tsv")
    counters = {"fit": 0, "full": 0}
    results = []
    for (_, case), frame in frames.items():
        size = case.rsplit("-", 1)[-1]
        row = {"case": case}
        if len(frame) == 1:
            row["error"] = frame[0]
        else:
            width, height, digest, micros = frame
            row.update(width=int(width), height=int(height), blake3=digest, micros=micros)
            if args.save:
                data = folder / f"{size}-{counters[size]:02d}.f32"
                if data.stat().st_size != row["width"] * row["height"] * 16:
                    raise RuntimeError(f"invalid frame length: {data}")
                with data.open("rb") as samples:
                    row.update(file=data.name, sha256=hashlib.file_digest(samples, "sha256").hexdigest())
            counters[size] += 1
        results.append(row)
    (folder / "frames.json").write_text(
        json.dumps({"source": str(photo), "workers": args.workers, "errors": errors,
                    "frames": results}, indent=2), encoding="utf-8")
    return counters


def capture_native(photos, destination, workers, bias_only, runtime, native_app):
    before = snapshot(photos, destination / "before.json")
    try:
        # Keep the Cargo output replaceable while this probe is running.
        executable = destination / "native_raw_prefix.exe"
        shutil.copy2(native_app, executable)
        with (destination / "stages.tsv").open("wb") as stdout:
            mode = ["--bias-only"] if bias_only else []
            subprocess.run([executable, str(workers), *mode, *photos],
                           env=dict(os.environ, LX_THREADS=str(workers)), stdout=stdout,
                           creationflags=subprocess.CREATE_NO_WINDOW, check=True, timeout=590)
        if bias_only:
            with os.add_dll_directory(str(runtime / "bin")):
                shim = ctypes.CDLL(str(runtime / "bin/dtbridge.dll"))
                bias = shim.p705_export_highlight_bias
                bias.argtypes = (ctypes.c_char_p, ctypes.c_float)
                bias.restype = ctypes.c_float
                rows = []
                for photo in photos:
                    value = bias(str(photo).encode("utf-8"), 0.75)
                    word = struct.pack(">f", value).hex()
                    rows.append(f"export-bias\t{photo}\t{word}")
                reference = "\n".join(rows) + "\n"
                (destination / "reference.tsv").write_text(reference, encoding="utf-8")
                if reference != (destination / "stages.tsv").read_text(encoding="utf-8"):
                    raise RuntimeError("native maker-note results differ from the isolated shim")
                print(f"Export highlight bias: {len(rows)}/{len(rows)} matched")
    finally:
        if before != snapshot(photos, destination / "after.json"):
            raise RuntimeError("source bytes changed during native RAW prefix probe")


def check_prefix(reference, native, saved_frames=None):
    records = (native / "stages.tsv").read_text(encoding="utf-8").splitlines()
    stages, rgb = {}, {}
    for line in records:
        fields = line.split("\t")
        if fields[0] == "stage":
            _, source, stage, *value = fields
            stages[str(Path(source)), stage] = value
        if fields[0] == "rgb":
            _, source, size, digest = fields
            rgb[str(Path(source)), size] = digest
    results = []
    lanes = {
        "P705_RGB": ("{size}", "demosaic-rgb"),
        "P705_UNSCALED_RGB": ("{size}-unscaled", "rcd-unscaled-rgb"),
        "P705_EXPOSURE_RGB": ("{size}-exposure-0", "exposure-rgb"),
    }
    conversions = {"channelmixerrgb": "lab-to-working", "colorout": "working-to-lab"}
    for folder in sorted(reference.iterdir()):
        data = json.loads((folder / "frames.json").read_text(encoding="utf-8"))
        source = str(Path(data["source"]))
        for line in (folder / "stderr.txt").read_text(encoding="utf-8", errors="replace").splitlines():
            fields = line.split("\t")
            if fields[0] in lanes and fields[2] == "0":
                _, size, _, digest = fields
                key, stage = lanes[fields[0]]
                results.append({"source": source, "size": size, "stage": stage,
                                "exact": rgb.get((source, key.format(size=size))) == digest})
            if fields[0] != "P705_STAGE" or fields[2] != "0":
                continue
            _, size, _, stage, priority, roi_in, channels_in, digest_in, roi, channels, digest = fields
            if stage in conversions:
                conversion = conversions[stage]
                expected = [*roi_in.split(",")[2:4], channels_in, digest_in]
                actual = stages.get((source, f"{size}-{conversion}"))
                results.append({"source": source, "size": size, "stage": conversion,
                                "exact": actual == expected, "expected": expected, "actual": actual})
            if stage not in ("rawprepare", "temperature", "highlights", "demosaic", "exposure",
                             "colorin", "channelmixerrgb", "sigmoid", "finalscale", "colorout"):
                continue
            key = stage if stage in ("rawprepare", "temperature") else f"{size}-{stage}"
            if stage == "exposure":
                key += f"-{priority}"
            expected = [*roi.split(",")[2:4], channels, digest]
            actual = stages.get((source, key))
            results.append({"source": source, "size": size, "stage": stage,
                            "exact": actual == expected, "expected": expected, "actual": actual})
        if saved_frames is not None:
            manifest = json.loads((saved_frames / folder.name / "frames.json").read_text(encoding="utf-8"))
            for size in ("fit", "full"):
                frame = next(row for row in manifest["frames"] if row["case"] == size)
                expected = [str(frame["width"]), str(frame["height"]), "4", frame["sha256"]]
                actual = stages.get((source, f"{size}-colorout"))
                results.append({"source": source, "size": size, "stage": "returned-frame",
                                "exact": actual == expected, "expected": expected, "actual": actual})
    report = native / f"compare-{reference.name}.json"
    report.write_text(json.dumps(results, indent=2), encoding="utf-8")
    for stage in sorted({row["stage"] for row in results}):
        group = [row for row in results if row["stage"] == stage]
        print(f"{stage}: {sum(row['exact'] for row in group)}/{len(group)}")
    return int(any(not row["exact"] for row in results) or not results)


def check_frames(reference, capture_paths):
    """Compare dimensions and packed float frame digests to the canonical save."""
    expected = {}
    for manifest in sorted(reference.glob("*/frames.json")):
        capture = json.loads(manifest.read_text(encoding="utf-8"))
        if capture["workers"] != 1:
            raise RuntimeError(f"expected a single-thread reference: {manifest}")
        for frame in capture["frames"]:
            if "blake3" in frame:
                key = (Path(capture["source"]).name, frame["case"])
                expected[key] = [str(frame["width"]), str(frame["height"]), frame["blake3"]]
    actual = {}
    errors = {}
    for capture_tsv in capture_paths:
        _, source_errors, frames = read_capture(capture_tsv)
        errors.update(source_errors)
        for (photo, case), frame in frames.items():
            key = (Path(photo).name, case)
            if key in actual and actual[key] != frame[:3]:
                raise RuntimeError(f"conflicting native captures for {key}: {capture_tsv}")
            actual[key] = frame[:3]
    exact = 0
    for key in sorted(expected.keys() | actual.keys()):
        if key in expected and expected[key] == actual.get(key):
            exact += 1
            continue
        outcome = actual.get(key)
        reason = outcome[0] if outcome and len(outcome) == 1 else "packed frame differs" if outcome else "missing frame"
        if key not in expected:
            reason = "missing reference"
        print(f"{key[0]} {key[1]}: {reason}")
    print(f"Packed frames: {exact}/{len(expected)}, captures: {len(actual)}, source errors: {len(errors)}")
    return int(not expected or exact != len(expected) or len(actual) != len(expected) or bool(errors))


def check_gpu(reference, capture_tsv, frames_dir, comparator):
    """Compare saved GPU RGBA words at the fixed 1e-5 absolute ceiling."""
    _, errors, frames = read_capture(capture_tsv)
    actual = {(Path(photo).name, case): frame for (photo, case), frame in frames.items()}
    expected = exact = 0
    for manifest in sorted(reference.glob("*/frames.json")):
        capture = json.loads(manifest.read_text(encoding="utf-8"))
        if capture["workers"] != 1:
            raise RuntimeError(f"expected a single-thread reference: {manifest}")
        photo = Path(capture["source"]).name
        for frame in capture["frames"]:
            if "sha256" not in frame:
                raise RuntimeError(f"expected a saved reference frame: {manifest}")
            expected += 1
            case = frame["case"]
            row = actual.get((photo, case), [])
            if row[:2] != [str(frame["width"]), str(frame["height"])]:
                print(f"{photo} {case}: missing frame or dimensions differ")
                continue
            source = manifest.parent / frame["file"]
            output = frames_dir / f"{photo}-{case}.f32"
            def reference_hash():
                with source.open("rb") as handle:
                    return hashlib.file_digest(handle, "sha256").hexdigest()
            if reference_hash() != frame["sha256"]:
                raise RuntimeError(f"reference frame has changed: {source}")
            try:
                result = subprocess.run([comparator, source, output], capture_output=True, text=True,
                                        timeout=590)
            finally:
                if reference_hash() != frame["sha256"]:
                    raise RuntimeError(f"reference frame has changed: {source}")
            print(f"{photo} {case}: {(result.stdout or result.stderr).strip()}", flush=True)
            exact += result.returncode == 0
    print(f"GPU frames within 1e-5: {exact}/{expected}, captures: {len(actual)}, source errors: {len(errors)}")
    return int(not expected or exact != expected or len(actual) != expected or bool(errors))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-name", choices=("runtime", "runtime-isolation", "runtime-part3", "runtime-part4"),
                        default="runtime")
    subcommands = parser.add_subparsers(dest="command", required=True)
    subcommands.add_parser("build")
    run = subcommands.add_parser("capture")
    run.add_argument("name")
    run.add_argument("workers", choices=(1, 8), type=int)
    run.add_argument("inputs", nargs="+", type=Path)
    run.add_argument("--jobs", type=int, default=1)
    run.add_argument("--save", action="store_true")
    run.add_argument("--trace", action="store_true")
    run.add_argument("--xmp", type=Path, help="render this masked sidecar at Fit and full")
    run.add_argument("--detail", action="store_true")
    run.add_argument("--seed-demosaic", action="store_true")
    run.add_argument("--split-demosaic", action="store_true")
    run.add_argument("--opencl", action="store_true", help="timing only, never a CPU frame reference")
    run.add_argument("--serial-module", help="comma-separated modules to run serially")
    frame_modes = run.add_mutually_exclusive_group()
    frame_modes.add_argument("--stock", action="store_true")
    frame_modes.add_argument("--warm", action="store_true",
                             help="time the first and repeated stock Fit and full frames")
    frame_modes.add_argument("--full-first", action="store_true",
                             help="time a full render without rendering Fit first")
    native = subcommands.add_parser("native-prefix")
    native.add_argument("name")
    native.add_argument("workers", choices=(1, 8), type=int)
    native.add_argument("inputs", nargs="+", type=Path)
    native.add_argument("--bias-only", action="store_true")
    native.add_argument("--native-app", type=Path, default=APP.parent / "examples/native_raw_prefix.exe")
    check = subcommands.add_parser("check-prefix")
    check.add_argument("reference", type=Path)
    check.add_argument("native", type=Path)
    check.add_argument("--saved-frames", type=Path)
    check_render = subcommands.add_parser("check-frames")
    check_render.add_argument("reference", type=Path)
    check_render.add_argument("capture_tsv", nargs="+", type=Path)
    gpu = subcommands.add_parser("check-gpu")
    gpu.add_argument("reference", type=Path)
    gpu.add_argument("capture_tsv", type=Path)
    gpu.add_argument("frames_dir", type=Path)
    gpu.add_argument("comparator", type=Path)
    args = parser.parse_args()
    args.runtime = WORK / args.runtime_name
    if args.command == "build":
        build(args.runtime)
        return
    if args.command == "check-gpu":
        return check_gpu(args.reference, args.capture_tsv, args.frames_dir, args.comparator)
    if args.command == "check-frames":
        return check_frames(args.reference, args.capture_tsv)
    if args.command == "check-prefix":
        if not args.native.resolve().is_relative_to(WORK):
            parser.error("native output must be within the oracle directory")
        return check_prefix(args.reference, args.native, args.saved_frames)

    output = WORK / args.name
    if output.parent != WORK or output.name in (".", "..", "runtime", "runtime-isolation", "runtime-part3", "runtime-part4", "tmp"):
        parser.error("name must be a new directory name within the oracle output")
    photos = set()
    for entry in args.inputs:
        for candidate in [entry] if entry.is_file() else entry.rglob("*"):
            if candidate.is_file() and candidate.suffix.lower()[1:] in PHOTO_SUFFIXES:
                photos.add(candidate.resolve())
    if not photos:
        parser.error("no corpus photos found")
    if args.command == "capture" and args.opencl and (
        args.save or args.trace or args.serial_module or args.detail
    ):
        parser.error("OpenCL timing must run without capture instrumentation")
    output.mkdir()
    if args.command == "native-prefix":
        capture_native(sorted(photos), output, args.workers, args.bias_only, args.runtime, args.native_app)
        return
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        runs = [pool.submit(capture, photo, output / f"{i:03d}-{photo.name}", args)
                for i, photo in enumerate(sorted(photos))]
        counts = [run.result() for run in runs]
    print({size: sum(count[size] for count in counts) for size in ("fit", "full")})


if __name__ == "__main__":
    raise SystemExit(main())
