"""P8-63 modes, called by the P8-59 gate and record runner."""
from contextlib import contextmanager
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


POINTS = ("exposure", "colorin", "channelmixerrgb", "colorbalancergb", "sigmoid")
MOSAIC = ("rawprepare", "temperature")
OPS = (*MOSAIC, "highlights", "highlights-reuse", "demosaic", *POINTS, "colorout", "finalscale")
MIN_INTERVAL = 20_000_000
MAX_REPEATS = 4000


@contextmanager
def using_env(**values):
    before = {key: os.environ.get(key) for key in values}
    try:
        for key, value in values.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = str(value)
        yield
    finally:
        for key, value in before.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def build(p, mode):
    api = p.legacy
    if mode == "build-gpu-modules":
        api.build(develop_only=True, gpu_module_probe=True)
        with p.gate("heavy"):
            api.run(["cargo", "build", "--offline", "--locked", "--release", "-p", "lx-pipe",
                     "--example", "p844_develop"], env=api.environment(), cwd=api.ROOT / "luminexis")
        dependencies = {f"lx-op-{op}": f"ports/lx-op-{op}" for op in (
            "rawprepare", "temperature", "sigmoid", "exposure", "colorout", "colorin",
            "channelmixerrgb", "colorbalancergb", "highlights", "finalscale", "filmicrgb",
            "colorequal", "atrous", "bilat", "hazeremoval", "sharpen", "shadhi",
            "agx", "basecurve", "rgbcurve", "toneequal",
        )}
        dependencies["lx-pipe"] = "luminexis/crates/lx-pipe"
        p.build_native_driver("p863-gpu-module", "gpu_module.rs", dependencies, source_dir="p863")
    else:
        api.build(develop_only=True, jpeg_oracle=p.WORK / "p863-dt-jpeg.exe")
        with p.gate("heavy"):
            api.run(["cargo", "build", "--offline", "--locked", "--release", "-p", "lx-app",
                     "--example", "p863_jpeg"], env=api.environment(), cwd=api.ROOT / "luminexis")


def gpu_cases(cameras):
    for camera in cameras:
        for op in OPS:
            if camera not in ("d750", "xt5") or (
                camera == "xt5" and op not in (*MOSAIC, "highlights", "highlights-reuse",
                                               "demosaic", "finalscale")
            ):
                continue
            routes = ("fit", "export-half") if op == "finalscale" else ("fit", "export-render")
            if op == "highlights-reuse":
                routes = ("fit",)
            for route in routes:
                yield camera, op, route


def gpu_blocker(op, route):
    if op in MOSAIC or (op in POINTS and route == "fit"):
        return None
    if op == "finalscale":
        if route == "fit":
            return "Fit resizes in demosaic for these rows"
        return "50% native finalscale replays selected rows of halo bands; resident row replay is missing"
    if op == "demosaic":
        return "native Fit sampling or halo-band geometry has no paired CPU fixture replay"
    if op == "highlights":
        return "shipped OpenCL opposed downloads row accumulators and reduces chroma on the host"
    if op == "highlights-reuse":
        return "native GPU caches the recovered mosaic and has no chroma-only reuse dispatch"
    if op == "colorout":
        return "native display LUT/output-profile boundary has no matching fixture replay"
    return "resident native export halo-band replay is missing for this stage"


@contextmanager
def photo_snapshots(p, root, sources, log):
    api = p.legacy
    hashes = {name: api.hash_file(path) for name, path in sources.items()}
    paths = {}
    try:
        for name, source in sources.items():
            log.write(f"{name} RAW SHA-256 before {hashes[name]}\n")
            folder = root / name
            folder.mkdir()
            path = folder / source.name
            shutil.copyfile(source, path)
            if api.hash_file(path) != hashes[name]:
                raise RuntimeError(f"{name} snapshot hash differs")
            paths[name] = path
        yield paths, hashes
    finally:
        changed = []
        for name, source in sources.items():
            digest = api.hash_file(source)
            log.write(f"{name} RAW SHA-256 after {digest}\n")
            if digest != hashes[name] or (name in paths and api.hash_file(paths[name]) != hashes[name]):
                changed.append(name)
            if name in paths and list(paths[name].parent.glob("*.xmp")):
                changed.append(f"{name} sidecar appeared")
        if changed:
            raise RuntimeError("Photo safety check failed: " + ", ".join(changed))


def measure_gpu(p, camera, op, route, root, log, faults):
    api, matrix = p.legacy, p.matrix
    bounds = matrix.WINDOWS["1080p"]
    native = p.WORK / "release/p863-gpu-module.exe"
    with photo_snapshots(p, root, {"photo": api.PHOTOS[camera]}, log) as (photos, hashes):
        photo = photos["photo"]
        plan = p.retry_faults(lambda: matrix.execute(
            api, [api.DEVELOP_LX, "plan", photo, root, "cpu", route, *map(str, bounds)],
            "P8-62 settings and regions", log, "proof"), log, faults)[0]
        raw_signature = api.record("P844_RAW", plan)
        command = matrix.commands_for(api, photo, root, route, "cpu", bounds, "proof")["dt"]
        anchor = root / "capture.bin"
        check = root / "check.bin"

        def invoke_dt(n):
            output = check if anchor.exists() else anchor
            output.unlink(missing_ok=True)
            with using_env(P859_CPU_MODULE=op, P859_CPU_FIXTURE=output, P863_GPU_REPEATS=n):
                stdout = p.retry_faults(lambda: matrix.execute(
                    api, command, f"{op} darktable OpenCL", log, "proof"), log, faults)[0]
            if api.record("P844_RAW", stdout) != raw_signature:
                raise RuntimeError("RAW decode differs")
            regions = api.record("P859_CPU_MODULE", stdout)[-2:]
            row = measurement("dt", op, n, stdout)
            if output == check:
                if api.hash_file(check) != digest:
                    raise RuntimeError("darktable capture changed from the CPU anchor")
                check.unlink()
            return row, regions

        def invoke_lx(n):
            stdout = p.retry_faults(lambda: matrix.execute(
                api, [native, op, anchor, str(n)], f"{op} native GPU", log, "proof"), log, faults)[0]
            return measurement("lx", op, n, stdout)

        dt, regions = invoke_dt(1)
        digest = api.hash_file(anchor)
        lx = invoke_lx(1)
        n = min(MAX_REPEATS, max(1, math.ceil(25_000_000 / min(dt["interval_ns"], lx["interval_ns"]))))
        while True:
            log.write(f"Repetitions per interval {n}\n")
            pairs = []
            for index in range(7):
                p.sample_guard()

                def pair():
                    if index % 2:
                        lx = invoke_lx(n)
                        dt, current = invoke_dt(n)
                    else:
                        dt, current = invoke_dt(n)
                        lx = invoke_lx(n)
                    if current != regions:
                        raise RuntimeError("module ROI changed from the CPU anchor")
                    if api.adapter_id(dt["adapter"]) != api.adapter_id(lx["adapter"]):
                        raise RuntimeError("physical adapters differ")
                    return {"dt": dt, "lx": lx}

                pairs.append(p.processor.paired(log, f"Pair {index + 1}", pair))
                shortest = min(pairs[-1][engine]["interval_ns"] for engine in ("dt", "lx"))
                if shortest < MIN_INTERVAL:
                    if n == MAX_REPEATS:
                        return dict(status="blocked", reason=f"{MAX_REPEATS} calls did not reach a 20 ms interval",
                                    repeats=n, shortest_interval_ns=shortest, regions=regions)
                    n = min(MAX_REPEATS, max(n + 1, math.ceil(n * 25_000_000 / shortest)))
                    break
            else:
                status = "review" if any(pair["lx"]["over_1e_5"] for pair in pairs) else "verified"
                samples = {engine: [pair[engine]["interval_ns"] / n for pair in pairs]
                           for engine in ("dt", "lx")}
                return dict(status=status, repeats=n, regions=regions, cpu_anchor_sha256=digest,
                            raw_sha256=hashes, samples_ns=samples, trials=pairs)


def measurement(engine, op, n, stdout):
    records = [line.split("\t")[1:] for line in stdout.splitlines()
               if line.startswith(f"P863_{engine.upper()}_GPU\t")]
    if len(records) != 1:
        raise RuntimeError(f"{engine} did not complete one resident replay of {op}")
    actual_op, count, elapsed, over, error = records[0]
    if actual_op != op or int(count) != n or int(elapsed) <= 0:
        raise RuntimeError(f"{engine} returned an invalid {op} timing")
    value = float(error)
    adapters = [line.split("\t", 1)[1] for line in stdout.splitlines() if line.startswith("P863_ADAPTER\t")]
    if len(adapters) != 1:
        raise RuntimeError(f"{engine} did not identify its physical adapter")
    return dict(interval_ns=int(elapsed), over_1e_5=int(over),
                max_linear_error=value if math.isfinite(value) else str(value), adapter=adapters[0])


def jpeg_cases(cameras, backends):
    for camera in cameras:
        for engine in backends:
            yield camera, engine, "100", "on"
            yield camera, engine, "50", "on"
            yield camera, engine, "100", "off"


def jpeg_metadata(file):
    """Inventory APP/COM segments up to the first scan; verify SOF sampling."""
    prefixes = ((0xe0, b"JFIF\0", "JFIF"), (0xe1, b"Exif\0\0", "EXIF"),
                (0xe1, b"http://ns.adobe.com/xap/1.0/\0", "XMP"),
                (0xe1, b"http://ns.adobe.com/xmp/extension/\0", "Extended XMP"),
                (0xe2, b"ICC_PROFILE\0", "ICC"),
                (0xed, b"Photoshop 3.0\0", "Photoshop resources (APP13)"),
                (0xee, b"Adobe", "Adobe APP14"))
    markers = {}
    sampling = None
    with file.open("rb") as image:
        if image.read(2) != b"\xff\xd8":
            raise RuntimeError("invalid JPEG start marker")
        while True:
            byte = image.read(1)
            if byte != b"\xff":
                raise RuntimeError("invalid JPEG header marker")
            while byte == b"\xff":
                byte = image.read(1)
            if byte == b"\xda":
                break
            if not byte or byte == b"\xd9":
                raise RuntimeError("JPEG has no scan")
            marker = byte[0]
            length = int.from_bytes(image.read(2), "big") - 2
            if length < 0:
                raise RuntimeError("invalid JPEG marker length")
            data = image.read(length)
            if len(data) != length:
                raise RuntimeError("truncated JPEG segment")
            if marker in (0xc0, 0xc1, 0xc2):
                if len(data) < 15 or data[5] != 3:
                    raise RuntimeError("expected three JPEG components")
                sampling = tuple(data[i] for i in (7, 10, 13))
            if 0xe0 <= marker <= 0xef or marker == 0xfe:
                name = next((name for kind, prefix, name in prefixes
                             if marker == kind and data.startswith(prefix)),
                            "COM" if marker == 0xfe else f"APP{marker - 0xe0}")
                markers[name] = markers.get(name, 0) + length
    if sampling != (0x11, 0x11, 0x11) or "ICC" not in markers:
        raise RuntimeError("JPEG does not contain 4:4:4 sampling and an embedded ICC profile")
    return dict(bytes=file.stat().st_size, subsampling="4:4:4", metadata_payload_bytes=markers)


def measure_jpeg(p, camera, backend, percent, sharpen, root, log, faults):
    api, matrix = p.legacy, p.matrix
    dt = p.WORK / "p863-dt-jpeg.exe"
    lx = p.WORK / "release/examples/p863_jpeg.exe"
    warm = (api.CORPUS / "rawspeed/fujifilm/Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF"
            if camera == "xt5" else api.PHOTOS["d850" if camera == "d750" else "d750"])
    with photo_snapshots(p, root, {"photo": api.PHOTOS[camera], "warm": warm}, log) as (photos, hashes):
        photo, warm = photos["photo"], photos["warm"]
        data, config, cache = root / "lx-data", root / "dt-config", p.WORK / "p863-jpeg-cache"
        for folder in (data, config, cache):
            folder.mkdir(exist_ok=True)
        xmp, warm_xmp = root / "edit.xmp", root / "warm.xmp"
        reference = root / "reference"
        reference.mkdir()

        def call(command, label, monitor=None):
            return p.retry_faults(lambda: matrix.execute(
                api, command, label, log, "proof", monitor=monitor), log, faults)

        def darktable(folder, mode, engine):
            return call([dt, api.S4 / "install/share/darktable", api.S4 / "install/lib/darktable",
                         config, cache, engine, percent, warm, warm_xmp, photo, xmp, folder, mode],
                        f"darktable {engine} {mode}", engine == "gpu" if mode == "sample" else None)

        def proof(left, right, threshold):
            stdout = call([dt, "compare", left, right, str(threshold)], "JPEG color proof")[0]
            w, h, over, error, profile = api.record("P863_JPEG_PROOF", stdout)
            return dict(dimensions=[int(w), int(h)], over=int(over), max_de=float(error),
                        profile_max_de=float(profile), threshold=threshold)

        with using_env(LX_DATA=data, LX_GPU="off", P863_JPEG_DECODE=None):
            call([lx, "plan", warm, warm_xmp], "warm edit")
            native_raw = api.record("P863_RAW", call([lx, "plan", photo, xmp], "sample edit")[0])
            baseline = darktable(reference, "reference", "cpu")[0]
            if api.record("P863_RAW", baseline) != native_raw:
                raise RuntimeError("decoded unsigned 16-bit RAW mosaics differ")
            _, _, _, _, w, h, name = api.record("P863_DT_JPEG", baseline)
            cpu_file = Path(name)
            calibrated = api.record("P863_CALIBRATED", call(
                [lx, "calibrate", photo, reference, reference / "encoder.rgb", w, h],
                "native encode of darktable encoder input")[0])
            native_calibration = Path(calibrated[0])
            (reference / "encoder.rgb").unlink()
            noise = proof(cpu_file, native_calibration, 0.5)
            if noise["profile_max_de"] > 1e-5:
                return dict(status="blocked", reason="embedded sRGB profile transforms differ",
                            same_input_proof=noise)
            if backend == "gpu":
                trace_dir = root / "trace"
                trace_dir.mkdir()
                stdout, stderr, _ = darktable(trace_dir, "trace", "gpu")
                trace = stdout + "\n" + stderr
                if not re.search(r"processed `demosaic[^']*' on GPU\b", trace):
                    raise RuntimeError("darktable GPU trace did not confirm OpenCL demosaic")
                (trace_dir / "timed.jpg").unlink()
                trace_dir.rmdir()

        # JPEG quantization turns a difference far below one code into a
        # whole changed block. The GPU rows are proven before it: native CPU
        # JPEG = darktable CPU JPEG, and native GPU = native CPU at 16 bits.
        # P8-61 proves darktable's own OpenCL export render of this edit.
        proof16 = None
        if backend == "gpu":
            files = {}
            for engine in ("cpu", "gpu"):
                for kind in ("tiff", "jpeg"):
                    if (engine, kind) == ("gpu", "jpeg"):
                        continue
                    folder = root / f"{engine}-{kind}"
                    folder.mkdir()
                    with using_env(LX_DATA=data, LX_GPU=None if engine == "gpu" else "off",
                                   P863_JPEG_DECODE=None, P863_TIFF16="1" if kind == "tiff" else None):
                        stdout, stderr, _ = call([lx, "export", warm, photo, folder, percent, sharpen],
                                                 f"native {engine} {kind} proof")
                    timed = stdout.split("P863_SAMPLE_BEGIN", 1)[1]
                    routes = {line.split()[2] for line in (stdout + "\n" + stderr).splitlines()
                              if line.startswith("Native Export: backend=")}
                    if routes != {f"backend={engine}"}:
                        raise RuntimeError("16-bit proof used a different backend")
                    files[engine, kind] = Path(api.record("P863_LX_JPEG", timed)[-1])
            _, _, largest, changed = api.record("P863_COMPARE16", call(
                [lx, "compare16", files["cpu", "tiff"], files["gpu", "tiff"]], "16-bit proof")[0])
            cpu_jpeg = proof(native_calibration, files["cpu", "jpeg"], 0.5)
            proof16 = dict(max_code16=int(largest), changed_samples=int(changed), limit_code16=32,
                           native_cpu_jpeg_vs_dt_cpu=cpu_jpeg)
            for file in files.values():
                file.unlink()
            if proof16["max_code16"] > 32 or cpu_jpeg["over"]:
                return dict(status="blocked", reason="picture proof before JPEG failed", proof16=proof16)

        samples = {engine: [] for engine in ("dt", "lx")}
        evidence = []
        comparisons = {}
        # The primary native proof uses a darktable CPU image through the
        # same native encoder. Also enforce a direct measured coding envelope.
        envelope = noise["max_de"] + 0.5

        def compare(left, right, threshold):
            key = (api.hash_file(left), api.hash_file(right), threshold)
            if key not in comparisons:
                comparisons[key] = proof(left, right, threshold)
            return comparisons[key]

        for index in range(7):
            p.sample_guard()
            with tempfile.TemporaryDirectory(prefix="pair-", dir=root) as temp:
                pair_root = Path(temp)
                for engine in samples:
                    (pair_root / engine).mkdir()

                def pair():
                    results = {}
                    for engine in ("dt", "lx") if index % 2 == 0 else ("lx", "dt"):
                        p.sample_guard()
                        folder = pair_root / engine
                        if engine == "dt":
                            stdout, _, peaks = darktable(folder, "sample", backend)
                            total, decode, render, encode, width, height, name = api.record("P863_DT_JPEG", stdout)
                        else:
                            with using_env(LX_DATA=data, LX_GPU=None if backend == "gpu" else "off",
                                           P863_JPEG_DECODE="1"):
                                stdout, _, peaks = call([lx, "export", warm, photo, folder, percent, sharpen],
                                                        "native JPEG sample", backend == "gpu")
                            timed = stdout.split("P863_SAMPLE_BEGIN", 1)[1]
                            on_gpu = "Native Export: backend=gpu" in timed
                            if on_gpu != (backend == "gpu") or (on_gpu and "backend=cpu fallback" in timed):
                                raise RuntimeError("native export fell back or used a different backend")
                            total, decode_render, encode, width, height, name = api.record("P863_LX_JPEG", timed)
                            decode, = api.record("P863_LX_DECODE", timed)
                            render = int(decode_render) - int(decode)
                        if [width, height] != [w, h] or min(map(int, (total, decode, render, encode))) <= 0:
                            raise RuntimeError(f"{engine} JPEG dimensions or timing boundaries differ")
                        results[engine] = (Path(name), dict(
                            total_ns=int(total), decode_ns=int(decode), render_ns=int(render),
                            encode_write_ns=int(encode), peak_bytes=peaks))
                    return results

                pair_result = p.processor.paired(log, f"JPEG pair {index + 1}", pair)
                dt_file, dt_record = pair_result["dt"]
                lx_file, lx_record = pair_result["lx"]
                dt_proof = compare(cpu_file, dt_file, 0.5)
                lx_proof = compare(native_calibration, lx_file, 0.5)
                direct = compare(cpu_file, lx_file, envelope)
                for engine, file, record in (("dt", dt_file, dt_record), ("lx", lx_file, lx_record)):
                    record.update(jpeg_metadata(file))
                    samples[engine].append(record["total_ns"])
                evidence.append(dict(dt=dt_record, lx=lx_record, dt_vs_cpu=dt_proof,
                                     lx_vs_cpu_same_encoder=lx_proof, lx_vs_cpu_file=direct))
                pixels_differ = lx_proof["over"] or direct["over"] or dt_proof["over"]
                if ((pixels_differ and proof16 is None)
                        or max(dt_proof["profile_max_de"], direct["profile_max_de"]) > 1e-5):
                    return dict(status="blocked", reason="JPEG proof exceeded its registered limit",
                                same_input_proof=noise, trials=evidence)
        return dict(status="verified", raw_sha256=hashes, samples_ns=samples, same_input_proof=noise,
                    coding_envelope_de=envelope, proof16=proof16, reference=jpeg_metadata(cpu_file), trials=evidence)


def suite(p, args):
    mode = args.mode
    api = p.legacy
    if mode.startswith("build-"):
        with (p.HOME_DIR / "build-retries.log").open("a", encoding="utf-8") as log:
            p.retry_faults(lambda: build(p, mode), log, [0])
        return 0
    gpu = mode == "gpu-modules"
    cases = gpu_cases(args.cameras) if gpu else jpeg_cases(args.cameras, args.backends)
    if gpu:
        binaries = (api.DEVELOP_DT, api.DEVELOP_LX, p.WORK / "release/p863-gpu-module.exe")
    else:
        binaries = (p.WORK / "p863-dt-jpeg.exe", p.WORK / "release/examples/p863_jpeg.exe")
    fingerprints = {file.name: api.hash_file(file) for file in (*binaries, api.S4 / "install/bin/libdarktable.dll")}
    path = p.HOME_DIR / f"{mode}.json"
    rows = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    if any(row["binaries"] != fingerprints for row in rows.values()):
        raise RuntimeError("P8-63 benchmark binaries changed since checkpoint")
    logs = Path(tempfile.mkdtemp(prefix=f"{mode}-", dir=p.HOME_DIR))
    for case in cases:
        key = "/".join(case)
        previous = rows.get(key)
        if previous and not (args.retry_blocked and previous["status"] == "blocked"):
            continue
        reason = gpu_blocker(*case[1:]) if gpu else (
            "Develop capture sharpening and darktable demosaic capture sharpening lack matching committed controls"
            if case[-1] == "on" else None)
        faults = [0]
        if reason:
            result = dict(status="blocked", reason=reason)
        else:
            log_path = logs / ("-".join(case) + ".log")
            try:
                with log_path.open("w", encoding="utf-8") as log, p.gate("bench"):
                    measure = measure_gpu if gpu else measure_jpeg

                    def attempt():
                        with tempfile.TemporaryDirectory(prefix="row-", dir=p.WORK) as temp:
                            return measure(p, *case, Path(temp), log, faults)

                    try:
                        result = p.at_normal_speed(attempt, log)
                    except (RuntimeError, OSError, ValueError, IndexError, subprocess.SubprocessError) as error:
                        if isinstance(error, p.matrix.MachineBusy):
                            raise
                        result = dict(status="blocked", reason=str(error))
                        log.write(f"Blocked: {error}\n")
                result["log"] = log_path.relative_to(p.HOME_DIR).as_posix()
            except p.matrix.MachineBusy as error:
                print(f"{key} paused: {error}", flush=True)
                return 3
        result.update(binaries=fingerprints, faults=faults[0])
        rows[key] = result
        p.save_json(path, rows)
    for key, row in rows.items():
        extra = row.get("reason", "")
        if row["status"] == "verified":
            stats = [f"{engine} " + p.times(p.matrix.stats(row["samples_ns"][engine]))
                     for engine in ("dt", "lx")]
            extra = f"{', '.join(stats)} ms; {p.demosaic_verdict(row)}"
        elif row["status"] == "review":
            errors = [float(pair["lx"]["max_linear_error"]) for pair in row["trials"]]
            extra = f"native max linear error {max(errors):.9g}"
        print(f"{key} {row['status']} {extra}", flush=True)
    return 0
