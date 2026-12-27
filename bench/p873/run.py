"""Single-row measuring tool for P8-73/P8-77. Run with UCRT64 Python on Windows."""
import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
BENCH = Path(__file__).resolve().parents[1]
os.environ.setdefault("P859_HOME_DIR", "D:/Dev-temp/luminexis/P8-77")
if sys.platform != "win32":
    raise SystemExit("The P8-73 controller requires the Windows darktable oracle and process counters.")


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sys.path.insert(0, str(BENCH / "p859"))
p = load("p859_controller", BENCH / "p859/run.py")
p.TASK = p.HOME_DIR.name
gpu = load("p863_controller", BENCH / "p863/task.py")
api = p.legacy
SPATIAL = {"colorequal": 168, "atrous": 288, "bilat": 60, "hazeremoval": 56}
MORE_CPU = {"sharpen": 52, "shadhi": 88, "agx": 184, "filmicrgb": 156, "basecurve": 560,
            "rgbcurve": 556, "toneequal": 112}
CPU_HEADERS = {**SPATIAL, **MORE_CPU}
GPU_HEADERS = {**SPATIAL, "highlights": 232, "colorout": 24, "finalscale": 44}
GPU_RESIDENT = {*GPU_HEADERS, "demosaic"}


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
    if op in MORE_CPU:
        registry = BENCH.parent / "luminexis/crates/lx-history/data/registry.tsv"
        row = next(line.split("\t") for line in registry.read_text(encoding="utf-8").splitlines()
                   if line.startswith(f"M\t{op}\t"))
        params = bytearray()
        for index, segment in enumerate(row[8].split("+")):
            params.extend(bytes(int(segment)) if index % 2 else bytes.fromhex(segment))
        if len(params) != MORE_CPU[op] - 40:
            raise RuntimeError(f"unexpected registry size for {op}")
        if op == "sharpen":
            struct.pack_into("<3f", params, 0, 2.0, 0.75, 0.5)
        elif op == "shadhi":
            struct.pack_into("<4f", params, 4, 40.0, 25.0, 0.0, -20.0)
        elif op == "agx":
            struct.pack_into("<f", params, 4, 1.1)
        elif op == "filmicrgb":
            struct.pack_into("<f", params, 56, 1.25)
        elif op == "rgbcurve":
            for channel in range(3):
                struct.pack_into("<6f", params, channel * 160, 0.0, 0.0, 0.5, 0.6, 1.0, 1.0)
                struct.pack_into("<i", params, 480 + channel * 4, 3)
        elif op == "toneequal":
            struct.pack_into("<f", params, 16, 0.5)
            struct.pack_into("<f", params, 24, -0.3)
        return bytes(params)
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
    if args.module in CPU_HEADERS:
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
        if op in CPU_HEADERS and meta[40:] != params_for(op):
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
    native_output = root / "native.f32"
    reference_output = root / "reference.f32"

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
        native_output.unlink(missing_ok=True)
        reference_output.unlink(missing_ok=True)
        with gpu.using_env(P877_CPU_OUTPUT=native_output, P877_CPU_REFERENCE=reference_output):
            stdout, _, peaks = p.matrix.execute(
                api, [native, args.module, fixture, args.route], "LUMINEXIS", log, "proof", False)
        width, height, scale, ns, unequal, maximum, rms = api.record("P873_CPU_PROOF", stdout)
        sample = dict(ns=int(ns), geometry=[width, height, scale], unequal=int(unequal),
                      max_abs=float(maximum), rms=float(rms), peaks=peaks)
        if sample["max_abs"] > 1e-5:
            # The fixture has equal input and output extents, four f32 lanes.
            pixels = int(width) * int(height)
            if not reference_output.exists():
                with fixture.open("rb") as source, reference_output.open("wb") as target:
                    source.seek(CPU_HEADERS[args.module] + pixels * 16)
                    shutil.copyfileobj(source, target, 1024 * 1024)
            try:
                result = subprocess.run([api.DEVELOP_DT, "--compare-perceptual",
                                         native_output, reference_output, str(pixels), width],
                                        env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
                                        text=True, errors="replace", timeout=590)
                log.write(result.stdout + result.stderr)
                match = re.search(r"P844_DE2000 pixels=\d+ max=(\S+) at_or_over_0.5=(\d+)", result.stdout)
                if result.returncode not in (0, 22) or not match:
                    raise RuntimeError("CPU Delta E 2000 comparison failed")
                sample.update(max_de2000=float(match[1]), pixels_at_or_over_0_5=int(match[2]))
            finally:
                native_output.unlink(missing_ok=True)
                reference_output.unlink(missing_ok=True)
        return sample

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
                    proof = fixture_proof(path, CPU_HEADERS[args.module], sample["regions"][0], args.module)
                    regions = sample["regions"]
                else:
                    current = fixture_proof(path, CPU_HEADERS[args.module], sample["regions"][0], args.module)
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
            for key in ("unequal", "max_abs", "rms", "max_de2000", "pixels_at_or_over_0_5"):
                pair["lx"].pop(key, None)
                if key in fresh:
                    pair["lx"][key] = fresh[key]
        check.unlink(missing_ok=True)
        if pair["dt"]["geometry"] != pair["lx"]["geometry"]:
            raise RuntimeError("native and oracle geometry differ")
        proof.update(regions=regions, workers=32, decoded_raw=raw_signature,
                     max_abs=pair["lx"]["max_abs"], rms=pair["lx"]["rms"])
        colour_pass = (pair["lx"].get("pixels_at_or_over_0_5") == 0
                       and pair["lx"].get("max_de2000", math.inf) < 0.5)
        if "max_de2000" in pair["lx"]:
            proof["max_de2000"] = pair["lx"]["max_de2000"]
            proof["pixels_at_or_over_0_5"] = pair["lx"]["pixels_at_or_over_0_5"]
        if not all(math.isfinite(proof[key]) for key in ("max_abs", "rms")) or (proof["max_abs"] > 1e-5 and not colour_pass):
            return dict(status="unequal", proof=proof)
        pairs.append(pair)
    proof["max_abs"] = max(pair["lx"]["max_abs"] for pair in pairs)
    proof["rms"] = max(pair["lx"]["rms"] for pair in pairs)
    if any("max_de2000" in pair["lx"] for pair in pairs):
        proof["max_de2000"] = max(pair["lx"].get("max_de2000", 0) for pair in pairs)
        proof["pixels_at_or_over_0_5"] = max(pair["lx"].get("pixels_at_or_over_0_5", 0) for pair in pairs)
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

    def against_fixture(path):
        """Distance of one output from darktable's CPU picture in the capture."""
        rgb, reference = root / "rgb.f32", root / "reference.f32"
        # The Lab modules write both pictures as linear RGB themselves.
        lab = args.module in ("atrous", "bilat")
        with gpu.using_env(P873_NATIVE_OUTPUT=None if lab else rgb, P877_CPU_OUTPUT=rgb if lab else None, P877_CPU_REFERENCE=reference if lab else None):
            stdout, _ = execute([native, "compare-cpu", args.module, anchor, path], "CPU picture proof")
        found = read_gpu_proof(stdout)
        if found["max_abs"] <= 1e-5 or args.module == "highlights":
            return found["max_abs"] <= 1e-5, found
        if args.module not in ("atrous", "bilat"):
            size = path.stat().st_size
            with anchor.open("rb") as source:
                source.seek(-size, os.SEEK_END)
                reference.write_bytes(source.read())
        w, h = map(int, baseline["regions"][1].split("@")[0].split(",")[2:])
        result = subprocess.run([api.DEVELOP_DT, "--compare-perceptual", rgb, reference, str(w * h), str(w)],
                                env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
                                text=True, errors="replace", timeout=590)
        log.write(result.stdout + result.stderr)
        match = re.search(r"P844_DE2000 pixels=\d+ max=(\S+) at_or_over_0.5=(\d+)", result.stdout)
        if result.returncode not in (0, 22) or not match:
            raise RuntimeError("GPU Delta E 2000 comparison failed")
        found.update(max_de2000=float(match[1]), pixels_at_or_over_0_5=int(match[2]))
        return not int(match[2]), found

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
        cpu_out = root / "cpu.f32"

        def demosaic(engine, fixture, monitor=None):
            if engine == "lx":
                out, peaks = execute([api.DEVELOP_LX, "gpu-demosaic", anchor, lx_out, "resident"],
                                     "native GPU demosaic", monitor)
            else:
                backend, target, mode = ("gpu", dt_out, "resident") if engine == "dt" else ("cpu", cpu_out, "proof")
                out, peaks = execute([api.ORACLE, photo, api.S4 / "install/share/darktable",
                                      api.S4 / "install/lib/darktable", config, cache, fixture, target, mode, backend],
                                     f"darktable {backend} demosaic", monitor)
            sample = dict(work=api.record("P844", out), peaks=peaks)
            if engine != "cpu":
                sample.update(adapter=api.record("P844_ADAPTER", out)[0], ns=int(api.record("P844_NS", out)[0]))
            return sample

        def against_cpu(path):
            """darktable's OpenCL demosaic departs from darktable's own CPU
            picture, so its CPU picture is the reference for both."""
            stdout, _ = execute([native, "compare-rgba", "demosaic", path, cpu_out], "demosaic proof")
            found = read_gpu_proof(stdout)
            w, h = map(int, reference["work"][4].split(",")[2:4])
            result = subprocess.run([api.DEVELOP_DT, "--compare-perceptual", path, cpu_out, str(w * h), str(w)],
                                    env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
                                    text=True, errors="replace", timeout=590)
            log.write(result.stdout + result.stderr)
            match = re.search(r"P844_DE2000 pixels=\d+ max=(\S+) at_or_over_0.5=(\d+)", result.stdout)
            if result.returncode not in (0, 22) or not match:
                raise RuntimeError("demosaic Delta E 2000 comparison failed")
            return dict(found, max_de2000=float(match[1]), pixels_at_or_over_0_5=int(match[2]))

        anchor = root / "anchor.bin"
        reference = demosaic("cpu", anchor)
        pairs = []
        for index in range(7 if args.measure else 1):
            order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
            pair = {}
            for engine in order:
                p.sample_guard()
                pair[engine] = demosaic(engine, capture, True if args.measure else None)
            if pair["dt"]["work"] != pair["lx"]["work"] or pair["dt"]["work"][-1] != reference["work"][-1]:
                raise RuntimeError("demosaic CFA, parameters, geometry or input differ")
            if api.adapter_id(pair["dt"]["adapter"]) != api.adapter_id(pair["lx"]["adapter"]):
                raise RuntimeError("physical adapters differ")
            difference = against_cpu(lx_out)
            if difference["pixels_at_or_over_0_5"]:
                return dict(status="unequal", fixture=reference["work"], **difference)
            pairs.append(pair)
        result = dict(status="verified" if args.measure else "proof-only", fixture=reference["work"],
                      opencl_against_cpu=against_cpu(dt_out), **difference)
        return dict(result, pairs=pairs, **stats(pairs)) if args.measure else result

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
        proof.update(regions=regions, workers=32, decoded_raw=raw_signature)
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
        proof["adapter"] = dt["adapter"]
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
            # darktable's OpenCL picture can depart from its own CPU picture.
            # The row stands when ours is the CPU picture.
            equal, ours = against_fixture(lx_out)
            baseline["opencl_against_cpu"] = against_fixture(dt_out)[1]
            pair["difference"] = ours
            if not equal:
                return dict(status="unequal", proof=baseline, **ours)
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
    x, y, w, h, scale, _, _ = (root / "steps.txt").read_text().split()
    if (x, y, scale) != ("0", "0", "3f800000"):
        raise RuntimeError("masked export plan is not scale 1")
    xmp = root / "base.xmp"
    xmp_hash = api.hash_file(xmp)
    cache = root.parent / "opencl-cache"
    cache.mkdir(exist_ok=True)
    dt_out = root / "dt-cli.tif"
    lx_out = root / "lx-0.tif"
    # Independently prove the shipped library's decode of this exact RAW and
    # XMP. The CLI uses the same library; the decode is before its perf clock.
    command = p.matrix.commands_for(api, photo, root, "export-file", "cpu", bounds, "proof")["dt"]
    stdout, _, _ = p.matrix.execute(api, command, "darktable decoded input proof", log, "proof")
    if api.record("P844_RAW", stdout) != raw:
        raise RuntimeError("darktable and native masked-export RAW decode differ")
    (root / "dt-0.tif").unlink(missing_ok=True)
    proof = dict(xmp_sha256=xmp_hash, decoded_raw=raw, extent=[int(w), int(h)], region=[0, 0], scale=1, workers=32)

    def darktable(timed, backend=args.backend):
        config = Path(tempfile.mkdtemp(prefix="cli-config-", dir=root))
        dt_out.unlink(missing_ok=True)
        cli = [api.S4 / "install/bin/darktable-cli.exe", photo, xmp, dt_out.as_posix(), "--hq", "true",
               "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC", "--core",
               "--datadir", api.S4 / "install/share/darktable", "--moduledir", api.S4 / "install/lib/darktable",
               "--configdir", config, "--cachedir", cache, "--library", ":memory:", "--threads", "32",
               "--conf", "write_sidecar_files=never", "--conf", "resourcelevel=large",
               "--conf", "plugins/imageio/format/tiff/bpp=32", "--conf", "plugins/imageio/format/tiff/compress=0",
               "--conf", f"opencl={'TRUE' if backend == 'gpu' else 'FALSE'}", "-d", "perf"]
        cli.extend(["-d", "opencl"] if backend == "gpu" else ["--disable-opencl"])
        monitor = (backend == "gpu") if timed else None
        stdout, stderr, peaks = p.matrix.execute(api, cli, "darktable-cli masked TIFF", log, "proof", monitor)
        if any(message in stdout + stderr for message in ("can't find history entry", "cannot get iop-order")):
            raise RuntimeError("darktable-cli did not accept the masked Exposure history")
        if backend == "gpu":
            device_proof = re.search(r"processed `demosaic[^']*' on GPU", stdout + stderr)
            if not device_proof:
                raise RuntimeError("darktable-cli did not process demosaic on OpenCL")
            log.write(device_proof[0] + "\n")
        sample = dict(peaks=peaks)
        if timed:
            times = re.findall(r"\[dev_process_export\] pixel pipeline processing took (\d+\.\d+) secs", stdout + stderr)
            if len(times) != 1:
                raise RuntimeError("missing unique CLI render-only perf clock")
            sample["ns"] = round(float(times[0]) * 1e9)
            log.write(f"P877_CLI_RENDER_NS\t{sample['ns']}\n")
        return sample

    def native(timed):
        lx_out.unlink(missing_ok=True)
        with gpu.using_env(P877_MASK_RENDER=1):
            stdout, _, peaks = p.matrix.execute(
                api, [api.DEVELOP_LX, "sample" if timed else "proof", photo, root, args.backend,
                      "export-file", *map(str, bounds)], "native masked export", log, "proof",
                (args.backend == "gpu") if timed else None)
        if api.hash_file(xmp) != xmp_hash or api.record("P844_RAW", stdout) != raw:
            raise RuntimeError("native RAW or shared XMP changed")
        if api.record("P844_STEP", stdout)[1:4] != [args.backend, "32", f"0,0,{w},{h},{scale}"]:
            raise RuntimeError("native masked export work differs")
        sample = dict(peaks=peaks)
        if timed:
            sample["ns"] = int(api.record("P877_RENDER_NS", stdout)[0])
        return sample

    def compare(ours=lx_out):
        comparison = subprocess.run([api.DEVELOP_LX, "compare-tiff", ours, reference, w, h],
                                    env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
                                    text=True, errors="replace", timeout=590)
        log.write(comparison.stdout + comparison.stderr)
        match = re.search(r"P844_RGB pixels=(\d+) over_1e-5=(\d+) max_abs=(\S+) rms=(\S+)", comparison.stdout)
        if comparison.returncode not in (0, 1) or not match or int(match[1]) != int(w) * int(h):
            raise RuntimeError("masked TIFF linear comparison failed")
        difference = dict(max_abs=float(match[3]), rms=float(match[4]))
        if comparison.returncode == 0 and int(match[2]) == 0:
            return True, difference
        result = subprocess.run(
            [api.DEVELOP_DT, "--compare-perceptual-tiff", ours, reference, w, h],
            env=api.environment(), creationflags=api.NO_WINDOW, capture_output=True,
            text=True, errors="replace", timeout=590)
        log.write(result.stdout + result.stderr)
        if result.returncode not in (0, 22):
            raise RuntimeError("masked TIFF Delta E 2000 comparison failed")
        maximum, rms, rejected = api.record("P873_TIFF_DE2000", result.stdout)
        difference.update(max_de2000=float(maximum), rms_de2000=float(rms), pixels_at_or_over_0_5=int(rejected))
        return result.returncode == 0, difference

    # darktable's OpenCL demosaic departs from its own CPU picture, so the CPU
    # picture is the reference for GPU rows.
    reference = dt_out
    if args.backend == "gpu":
        reference = root / "dt-cpu.tif"
        darktable(False, "cpu")
        dt_out.replace(reference)
    # Picture proof also primes shader caches before any timed pairs.
    darktable(False)
    if args.backend == "gpu":
        proof["opencl_against_cpu"] = compare(dt_out)[1]
    native(False)
    equal, difference = compare()
    if not equal or not args.measure:
        return dict(status="proof-only" if equal else "unequal", proof=proof, **difference)
    pairs = []
    for index in range(7):
        order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
        log.write(f"Pair {index + 1} {' '.join(order)}\n")
        pair = {}
        for engine in order:
            p.sample_guard()
            pair[engine] = (darktable if engine == "dt" else native)(True)
        equal, pair["difference"] = compare()
        if not equal:
            return dict(status="unequal", proof=proof, **pair["difference"])
        pairs.append(pair)
    result = dict(status="verified", proof=proof, pairs=pairs, **stats(pairs),
                  max_abs=max(pair["difference"]["max_abs"] for pair in pairs),
                  rms=max(pair["difference"]["rms"] for pair in pairs))
    if any("max_de2000" in pair["difference"] for pair in pairs):
        result["max_de2000"] = max(pair["difference"].get("max_de2000", 0) for pair in pairs)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("build-cpu", "build-gpu", "cpu", "gpu", "mask"))
    parser.add_argument("--module", choices=(*CPU_HEADERS, "highlights", "demosaic", "colorout", "finalscale"))
    parser.add_argument("--camera", choices=("d750", "d850", "xt5"), default="d750")
    parser.add_argument("--route", choices=("fit", "export-render", "export-half"), default="fit")
    parser.add_argument("--measure", action="store_true", help="time a supported GPU row outside the sandbox or a masked export")
    parser.add_argument("--mask", choices=("radial", "luminosity"))
    parser.add_argument("--backend", choices=("cpu", "gpu"), default="cpu")
    args = parser.parse_args()
    p.configure()
    if args.mode == "build-cpu":
        p.build_cpu_modules(parallel_compare=True)
        return 0
    if args.mode == "build-gpu":
        gpu.build(p, "build-gpu-modules")
        api.build(c_only=True, gpu_module_probe=True, parallel_compare=True)
        return 0
    if args.mode != "mask" and (not args.module or (args.mode == "cpu" and (
        args.module not in CPU_HEADERS or args.route == "export-half"
    ))):
        parser.error("choose a module and route supported by the selected backend")
    if args.measure and args.mode != "mask" and (args.mode != "gpu" or args.module not in GPU_RESIDENT):
        parser.error("no matched resident timing span for this module")
    if args.mode == "gpu":
        if args.module in MORE_CPU:
            parser.error("no GPU fixture replay for this CPU-only probe")
        if args.module in ("demosaic", "colorout") and args.route != "export-render":
            parser.error("use --route export-render for the scale-one sensor capture")
        if args.module == "finalscale" and args.route != "export-half":
            parser.error("use --route export-half for the full-input, half-output resampling proof")
    if args.mode == "cpu":
        api.DEVELOP_DT = p.WORK / "p859-dt-cpu-modules.exe"
    if args.mode == "mask":
        if not args.mask:
            parser.error("choose a radial or luminosity mask")
        args.camera = "d850"
        key = f"mask-{args.mask}-d850-{args.backend}" + ("-timed" if args.measure else "")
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
