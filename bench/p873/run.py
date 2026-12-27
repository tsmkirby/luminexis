"""Single-row measuring tool for P8-73. Run with UCRT64 Python on Windows."""
import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import statistics
import struct
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
BENCH = Path(__file__).resolve().parents[1]
os.environ.setdefault("P859_HOME_DIR", "D:/Dev-temp/luminexis/P8-73")
if sys.platform != "win32":
    raise SystemExit("The P8-73 controller requires the Windows darktable oracle and process counters.")


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sys.path.insert(0, str(BENCH / "p859"))
p = load("p859_controller", BENCH / "p859/run.py")
p.TASK = "P8-73"
gpu = load("p863_controller", BENCH / "p863/task.py")
api = p.legacy
SPATIAL = {"colorequal": 168, "atrous": 288, "bilat": 60, "hazeremoval": 56}
GPU_HEADERS = {**SPATIAL, "highlights": 232, "colorout": 24, "finalscale": 44}
GPU_RESIDENT = {"colorequal", "bilat", "colorout", "finalscale"}


def params_for(op):
    """Fixed non-neutral history at roughly +50 on the Presence controls."""
    if op == "colorequal":
        saturation = [1.0] * 8
        saturation[5] = 1.4
        return struct.pack("<6fi25f", 0.1, 1, 0, 1, 1.5, 1, 1,
                           *saturation, *([0.0] * 8), *([1.0] * 8), 0)
    if op == "atrous":
        return struct.pack("<i61f", 3, *([i / 5 for i in range(6)] * 5),
                           0.5, 0.565, 0.6, 0.5, 0.5, 0.5,
                           *([0.5] * 12), *([0.0] * 12), 1.0)
    if op == "bilat":
        return struct.pack("<i4f", 1, 0.5, 0.5, 0.375, 0.35)
    if op == "hazeremoval":
        return struct.pack("<2f2i", 0.4, 0.5, 0, 1)
    raise ValueError(op)


def setup_row(args, root, photo, log):
    bounds = p.matrix.WINDOWS["1080p"]
    plan_route = "export-render" if args.route == "export-half" else args.route
    plan, _, _ = p.matrix.execute(
        api, [api.DEVELOP_LX, "plan", photo, root, "cpu", plan_route, *map(str, bounds)],
        "plan", log, "proof")
    steps = root / "steps.txt"
    x, y, w, h, scale, op, data = steps.read_text().split()
    if args.route == "export-half":
        w, h, scale = str(int(w) // 2), str(int(h) // 2), "3f000000"
    if args.module in SPATIAL:
        op, data = args.module, params_for(args.module).hex()
    steps.write_text(f"{x} {y} {w} {h} {scale} {op} {data}\n", encoding="ascii")
    command = p.matrix.commands_for(api, photo, root, args.route, "cpu", bounds, "proof")["dt"]
    return command, api.record("P844_RAW", plan)


def fixture_proof(path, header, region_in, op):
    columns = region_in.split("@")[0].split(",")
    size = int(columns[2]) * int(columns[3]) * (4 if op == "highlights" else 16)
    with path.open("rb") as source:
        meta = source.read(header)
        if len(meta) != header:
            raise RuntimeError("truncated fixture header")
        if op in SPATIAL and meta[40:] != params_for(op):
            raise RuntimeError("captured parameters differ from requested history")
        digest = hashlib.sha256()
        whole = hashlib.sha256(meta)
        while size:
            block = source.read(min(size, 1024 * 1024))
            if not block:
                raise RuntimeError("truncated fixture input")
            digest.update(block)
            whole.update(block)
            size -= len(block)
        while block := source.read(1024 * 1024):
            whole.update(block)
    return dict(input_sha256=digest.hexdigest(), fixture_sha256=whole.hexdigest(),
                header_hex=meta.hex())


def stats(pairs):
    values = {engine: [pair[engine]["ns"] / 1e6 for pair in pairs] for engine in ("lx", "dt")}
    lx, dt = values["lx"], values["dt"]
    verdict = ("faster" if max(lx) < min(dt) else "slower" if max(dt) < min(lx) else "level")
    return dict(verdict=verdict, milliseconds={
        key: [min(samples), statistics.median(samples), max(samples)]
        for key, samples in values.items()
    })


def cpu_row(args, root, photo, log):
    command, raw_signature = setup_row(args, root, photo, log)
    anchor, check = root / "anchor.bin", root / "check.bin"
    native = p.WORK / "release/p859-cpu-modules.exe"

    def darktable(path):
        # Each process starts with fresh settings. The oracle only writes the fixture.
        config = Path(tempfile.mkdtemp(prefix="config-", dir=root))
        cmd = [*command[:4], config, *command[5:]]
        with gpu.using_env(P859_CPU_MODULE=args.module, P859_CPU_FIXTURE=path):
            stdout, _, peaks = p.matrix.execute(api, cmd, "darktable", log, "proof", False)
        if api.record("P844_RAW", stdout) != raw_signature:
            raise RuntimeError("darktable and native RAW decode differ")
        _, width, height, scale, ns, *regions = api.record("P859_CPU_MODULE", stdout)
        return dict(ns=int(ns), geometry=[width, height, scale], regions=regions, peaks=peaks)

    def luminexis(fixture):
        stdout, _, peaks = p.matrix.execute(
            api, [native, args.module, fixture, args.route], "LUMINEXIS", log, "proof", False)
        width, height, scale, ns, unequal, maximum, rms = api.record("P873_CPU_PROOF", stdout)
        return dict(ns=int(ns), geometry=[width, height, scale], unequal=int(unequal),
                    max_abs=float(maximum), rms=float(rms), peaks=peaks)

    pairs = []
    for index in range(7):
        order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
        log.write(f"Pair {index + 1} {' '.join(order)}\n")
        pair = {}
        fixture = anchor
        changed_output = False
        for engine in order:
            p.sample_guard()
            if engine == "dt":
                path = anchor if index == 0 else check
                sample = darktable(path)
                if index == 0:
                    proof = fixture_proof(path, SPATIAL[args.module], sample["regions"][0], args.module)
                    regions = sample["regions"]
                else:
                    current = fixture_proof(path, SPATIAL[args.module], sample["regions"][0], args.module)
                    if sample["regions"] != regions or any(
                        current[key] != proof[key] for key in ("input_sha256", "header_hex")
                    ):
                        raise RuntimeError("darktable ROI, input or parameters changed")
                    changed_output = current["fixture_sha256"] != proof["fixture_sha256"]
                    sample["fixture_sha256"] = current["fixture_sha256"]
                    fixture = check if changed_output else anchor
                pair[engine] = sample
            else:
                pair[engine] = luminexis(fixture)
        if changed_output and order[0] == "lx":
            # The timed native call preceded this darktable sample. Check the new
            # reference after the pair while retaining the original native time.
            fresh = luminexis(check)
            pair["lx"].update((key, fresh[key]) for key in ("unequal", "max_abs", "rms"))
        check.unlink(missing_ok=True)
        if pair["dt"]["geometry"] != pair["lx"]["geometry"]:
            raise RuntimeError("native and oracle geometry differ")
        proof.update(regions=regions, workers=32, decoded_raw=raw_signature,
                     max_abs=pair["lx"]["max_abs"], rms=pair["lx"]["rms"])
        if not all(math.isfinite(proof[key]) for key in ("max_abs", "rms")) or proof["max_abs"] > 1e-5:
            return dict(status="unequal", proof=proof)
        pairs.append(pair)
    proof["max_abs"] = max(pair["lx"]["max_abs"] for pair in pairs)
    proof["rms"] = max(pair["lx"]["rms"] for pair in pairs)
    return dict(status="verified", proof=proof, pairs=pairs, **stats(pairs))


def read_gpu_proof(stdout):
    _, unequal, maximum, rms = api.record("P873_GPU_PROOF", stdout)
    return dict(unequal=int(unequal), max_abs=float(maximum), rms=float(rms))


def gpu_row(args, root, photo, log):
    native = p.WORK / "release/p863-gpu-module.exe"
    capture, dt_out, lx_out = (root / name for name in ("capture.bin", "opencl.f32", "native.f32"))

    def execute(command, name, monitor=None):
        stdout, _, peaks = p.matrix.execute(api, command, name, log, "proof", monitor)
        return stdout, peaks

    def compare_dumps():
        stdout, _ = execute([native, "compare-rgba", args.module, lx_out, dt_out], "GPU output proof")
        return read_gpu_proof(stdout)

    def equal_work(difference, proof):
        if difference["max_abs"] <= 1e-5:
            return True
        if args.module not in ("colorequal", "hazeremoval", "colorout", "finalscale"):
            return False
        w, h = map(int, proof["regions"][1].split("@")[0].split(",")[2:])
        result = subprocess.run([api.DEVELOP_DT, "--compare-perceptual", lx_out, dt_out, str(w * h), str(w)],
                                env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
                                text=True, errors="replace", timeout=590)
        log.write(result.stdout + result.stderr)
        match = re.search(r"P844_DE2000 pixels=\d+ max=(\S+) at_or_over_0.5=(\d+)", result.stdout)
        if result.returncode not in (0, 22) or not match:
            raise RuntimeError("GPU Delta E 2000 comparison failed")
        difference["max_de2000"] = float(match[1])
        return int(match[2]) == 0 and difference["max_de2000"] < 0.5

    if args.module == "demosaic":
        config, cache = root / "config", root.parent / "opencl-cache"
        config.mkdir()
        cache.mkdir(exist_ok=True)
        dt, _ = execute([api.ORACLE, photo, api.S4 / "install/share/darktable",
                         api.S4 / "install/lib/darktable", config, cache, capture, dt_out, "proof", "gpu"],
                        "darktable OpenCL demosaic")
        lx, _ = execute([api.DEVELOP_LX, "gpu-demosaic", capture, lx_out, "proof"], "native GPU demosaic")
        if api.record("P844", dt) != api.record("P844", lx):
            raise RuntimeError("demosaic CFA, parameters, geometry or input differ")
        if api.adapter_id(api.record("P844_ADAPTER", dt)[0]) != api.adapter_id(api.record("P844_ADAPTER", lx)[0]):
            raise RuntimeError("physical adapters differ")
        difference = compare_dumps()
        return dict(status="proof-only" if difference["max_abs"] <= 1e-5 else "unequal",
                    fixture=api.record("P844", dt), **difference)

    command, raw_signature = setup_row(args, root, photo, log)
    anchor = root / "anchor.bin"

    def darktable(path):
        config = Path(tempfile.mkdtemp(prefix="config-", dir=root))
        cmd = [*command[:4], config, *command[5:]]
        dt_out.unlink(missing_ok=True)
        with gpu.using_env(P859_CPU_MODULE=args.module, P859_CPU_FIXTURE=path,
                           P863_GPU_REPEATS=1, P873_GPU_OUTPUT=dt_out,
                           P873_GPU_TIMING=1 if args.measure else None):
            stdout, peaks = execute(cmd, "darktable OpenCL", True if args.measure else None)
        if api.record("P844_RAW", stdout) != raw_signature:
            raise RuntimeError("RAW decodes differ")
        if api.record("P873_OPENCL_OUTPUT", stdout) != [args.module] or not dt_out.exists():
            raise RuntimeError("missing shipped OpenCL output")
        regions = api.record("P859_CPU_MODULE", stdout)[-2:]
        proof = fixture_proof(path, GPU_HEADERS[args.module], regions[0], args.module)
        proof["regions"] = regions
        sample = dict(adapter=api.record("P863_ADAPTER", stdout)[0], peaks=peaks)
        if args.measure:
            sample["ns"] = int(api.record("P873_OPENCL_TIMED", stdout)[1])
        return proof, sample

    def check_adapter(left, right):
        if api.adapter_id(left) != api.adapter_id(right):
            raise RuntimeError("physical adapters differ")

    if not args.measure:
        proof, dt = darktable(capture)
        with gpu.using_env(P873_NATIVE_OUTPUT=lx_out):
            stdout, _ = execute([native, "prove", args.module, capture, dt_out], "native GPU proof")
        check_adapter(dt["adapter"], api.record("P863_ADAPTER", stdout)[0])
        difference = read_gpu_proof(stdout)
        return dict(status="proof-only" if equal_work(difference, proof) else "unequal",
                    proof=proof, **difference)

    pairs = []
    for index in range(7):
        order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
        log.write(f"Pair {index + 1} {' '.join(order)}\n")
        pair = {}
        for engine in order:
            p.sample_guard()
            if engine == "dt":
                proof, pair["dt"] = darktable(anchor if index == 0 else capture)
                if index == 0:
                    baseline = proof
                elif any(proof[key] != baseline[key] for key in ("regions", "header_hex", "input_sha256")):
                    raise RuntimeError("OpenCL ROI, parameters or input changed")
                capture.unlink(missing_ok=True)
            else:
                stdout, peaks = execute([native, "time-resident", args.module, anchor, lx_out],
                                       "native GPU", True)
                pair["lx"] = dict(adapter=api.record("P863_ADAPTER", stdout)[0], peaks=peaks,
                                  ns=int(api.record("P873_NATIVE_TIMED", stdout)[0]))
        check_adapter(pair["dt"]["adapter"], pair["lx"]["adapter"])
        pair["difference"] = compare_dumps()
        if not equal_work(pair["difference"], proof):
            return dict(status="unequal", proof=baseline, **pair["difference"])
        pairs.append(pair)
    return dict(status="verified", proof=baseline, pairs=pairs, **stats(pairs),
                max_de2000=max((pair["difference"].get("max_de2000", 0) for pair in pairs), default=0),
                max_abs=max(pair["difference"]["max_abs"] for pair in pairs),
                rms=max(pair["difference"]["rms"] for pair in pairs))


def mask_row(args, root, photo, log):
    bounds = p.matrix.WINDOWS["1080p"]
    with gpu.using_env(P873_EXPOSURE_MASK=args.mask):
        plan, _, _ = p.matrix.execute(
            api, [api.DEVELOP_LX, "plan", photo, root, "cpu", "export-file", *map(str, bounds)],
            "shared masked XMP plan", log, "proof")
    raw = api.record("P844_RAW", plan)
    _, _, w, h, scale, _, _ = (root / "steps.txt").read_text().split()
    if scale != "3f800000":
        raise RuntimeError("masked export plan is not scale 1")
    xmp = root / "base.xmp"
    xmp_hash = api.hash_file(xmp)
    config, cache = root / "config", root.parent / "opencl-cache"
    config.mkdir()
    cache.mkdir(exist_ok=True)
    dt_out = root / "dt-cli.tif"
    cli = [api.S4 / "install/bin/darktable-cli.exe", photo, xmp, dt_out.as_posix(), "--hq", "true",
           "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC", "--core",
           "--datadir", api.S4 / "install/share/darktable", "--moduledir", api.S4 / "install/lib/darktable",
           "--configdir", config, "--cachedir", cache, "--library", ":memory:", "--threads", "32",
           "--conf", "write_sidecar_files=never", "--conf", "resourcelevel=large",
           "--conf", "plugins/imageio/format/tiff/bpp=32", "--conf", "plugins/imageio/format/tiff/compress=0",
           "--conf", f"opencl={'TRUE' if args.backend == 'gpu' else 'FALSE'}"]
    cli.extend(["-d", "opencl"] if args.backend == "gpu" else ["--disable-opencl"])
    stdout, stderr, _ = p.matrix.execute(api, cli, "darktable-cli masked TIFF", log, "proof")
    if any(message in stdout + stderr for message in ("can't find history entry", "cannot get iop-order")):
        raise RuntimeError("darktable-cli did not accept the masked Exposure history")
    lx, _, _ = p.matrix.execute(
        api, [api.DEVELOP_LX, "proof", photo, root, args.backend, "export-file", *map(str, bounds)],
        "native masked export", log, "proof")
    if api.hash_file(xmp) != xmp_hash or api.record("P844_RAW", lx) != raw:
        raise RuntimeError("native RAW or shared XMP changed")
    try:
        comparison, _, _ = p.matrix.execute(
            api, [api.DEVELOP_LX, "compare-tiff", root / "lx-0.tif", dt_out, w, h],
            "masked TIFF proof", log, "proof")
    except RuntimeError as error:
        if "exited 1 " not in str(error):
            raise
        result = subprocess.run(
            [api.DEVELOP_DT, "--compare-perceptual-tiff", root / "lx-0.tif", dt_out, w, h],
            env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
            text=True, errors="replace", timeout=590)
        log.write(result.stdout + result.stderr)
        if result.returncode not in (0, 22):
            raise RuntimeError("masked TIFF Delta E 2000 comparison failed")
        maximum, rms, rejected = api.record("P873_TIFF_DE2000", result.stdout)
        return dict(status="proof-only" if result.returncode == 0 else "unequal",
                    max_de2000=float(maximum), rms_de2000=float(rms), pixels_at_or_over_0_5=int(rejected),
                    xmp_sha256=xmp_hash, native_decoded_raw=raw, extent=[int(w), int(h)])
    return dict(status="proof-only", comparison=comparison.strip(), xmp_sha256=xmp_hash,
                native_decoded_raw=raw, extent=[int(w), int(h)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("build-cpu", "build-gpu", "cpu", "gpu", "mask"))
    parser.add_argument("--module", choices=(*SPATIAL, "highlights", "demosaic", "colorout", "finalscale"))
    parser.add_argument("--camera", choices=("d750", "d850", "xt5"), default="d750")
    parser.add_argument("--route", choices=("fit", "export-render", "export-half"), default="fit")
    parser.add_argument("--measure", action="store_true", help="time a supported resident GPU row outside the sandbox")
    parser.add_argument("--mask", choices=("radial", "luminosity"))
    parser.add_argument("--backend", choices=("cpu", "gpu"), default="cpu")
    args = parser.parse_args()
    p.configure()
    if args.mode == "build-cpu":
        p.build_cpu_modules()
        return 0
    if args.mode == "build-gpu":
        gpu.build(p, "build-gpu-modules")
        api.build(c_only=True, gpu_module_probe=True, parallel_compare=True)
        return 0
    if args.mode != "mask" and (not args.module or (args.mode == "cpu" and (
        args.module not in SPATIAL or args.route == "export-half"
    ))):
        parser.error("choose a module and route supported by the selected backend")
    if args.measure and (args.mode != "gpu" or args.module not in GPU_RESIDENT):
        parser.error("no matched resident timing span for this module")
    if args.mode == "gpu":
        if args.module in ("demosaic", "highlights", "colorout") and args.route != "export-render":
            parser.error("use --route export-render for the scale-one sensor capture")
        if args.module == "finalscale" and args.route != "export-half":
            parser.error("use --route export-half for the full-input, half-output resampling proof")
    if args.mode == "cpu":
        api.DEVELOP_DT = p.WORK / "p859-dt-cpu-modules.exe"
    if args.mode == "mask":
        if not args.mask:
            parser.error("choose a radial or luminosity mask")
        args.camera = "d850"
        key = f"mask-{args.mask}-d850-{args.backend}"
    else:
        key = f"{args.mode}-{args.module}-{args.camera}-{args.route}" + ("-timed" if args.measure else "")
    with p.gate("bench"), tempfile.TemporaryDirectory(prefix=key + "-", dir=p.WORK) as scratch:
        root = Path(scratch)
        with (p.HOME_DIR / (key + ".log")).open("w", encoding="utf-8") as log:
            try:
                with gpu.photo_snapshots(p, root, {"photo": api.PHOTOS[args.camera]}, log) as (photos, hashes):
                    row = {"cpu": cpu_row, "gpu": gpu_row, "mask": mask_row}[args.mode](
                        args, root, photos["photo"], log)
                    row["raw_sha256"] = hashes["photo"]
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                row = {"status": "blocked", "reason": str(error)}
            log.write(json.dumps(row, indent=2) + "\n")
    p.save_json(p.HOME_DIR / (key + ".json"), row)
    print(json.dumps({key: value for key, value in row.items() if key != "pairs"}, indent=2))
    return 0 if row["status"] in ("verified", "proof-only") else 1


if __name__ == "__main__":
    sys.exit(main())
