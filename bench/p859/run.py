"""Fresh P8-59 whole-action replay. Persistent rows and raw logs live on D:."""

import argparse
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import json
from math import comb
import os
from pathlib import Path
import re
import shutil
import subprocess
import struct
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "p844"))
import develop_matrix as matrix
import run as legacy
import processor

MODULE_MODE = bool({"cpu-modules", "build-cpu-modules"}.intersection(sys.argv[1:]))
P863_MODES = ("gpu-modules", "build-gpu-modules", "jpeg-export", "build-jpeg-export")
TASK = ("P8-63" if set(P863_MODES).intersection(sys.argv[1:])
        else "P8-62" if MODULE_MODE else "P8-59")
HOME_DIR = Path(os.environ.get("P859_HOME_DIR", f"D:/Dev-temp/luminexis/{TASK}"))
WORK = HOME_DIR / "target"
REPORT = legacy.ROOT / "docs/tasks/P8-59-result.md"
CASES = ("fit", *matrix.EDITS, "zoom", "pan", "loupe", "export-render")
DETAIL = ("zoom", "pan", "loupe")
CAMERAS = ("d750", "d850", "xt5")
FAULTS = ("0xC0000005", "0xC000001D", "0x80000003", "0xC0000409", "0xC0000374")
RECORD = HOME_DIR / "whole-actions.json"
ISOLATED_RECORD = HOME_DIR / "isolated-demosaic.json"
GPU_DEMOSAIC_RECORD = HOME_DIR / "stage2-gpu-demosaic-proof.json"
PROFILE_RECORD = HOME_DIR / "profile.json"
PARITY_RECORD = HOME_DIR / "stage2-cpu-parity.json"
CPU_MODULE_RECORD = HOME_DIR / "stage2-cpu-modules.json"
MODULE_REPORT = legacy.ROOT / "docs/tasks/P8-62-result.md"
SHARPEN_RECORD = HOME_DIR / "stage2-native-sharpen.json"


class ProcessEntry(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD),
        ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
        ("parent_pid", wintypes.DWORD), ("priority", wintypes.LONG), ("flags", wintypes.DWORD),
        ("image", wintypes.WCHAR * 260),
    ]


@contextmanager
def gate(kind):
    command = [legacy.PYTHON, legacy.GATE]
    acquired = False
    deadline = time.monotonic() + 20 * 60
    try:
        while time.monotonic() < deadline:
            status = subprocess.run([*command, kind, TASK, "0"], timeout=25,
                                    creationflags=legacy.NO_WINDOW).returncode
            blockers = legacy.GATE.parent.joinpath("gate").glob("heavy-*")
            other_heavy = any(path.name != f"heavy-{TASK}" and path.exists()
                              and time.time() - path.stat().st_mtime < 3600 for path in blockers)
            if status == 0 and (kind != "heavy" or not other_heavy):
                acquired = True
                legacy.require_memory()
                yield
                return
            if status not in (0, 1):
                raise RuntimeError(f"{TASK} gate exited {status}")
            legacy.run([*command, "done", TASK])
            time.sleep(5)
        raise matrix.MachineBusy(f"{TASK} machine gate stayed busy for 20 minutes")
    finally:
        if acquired:
            legacy.run([*command, "done", TASK])


def configure():
    ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002 | 0x8000)
    WORK.mkdir(parents=True, exist_ok=True)
    legacy.WORK = WORK
    legacy.ORACLE = WORK / "p844-dt.exe"
    legacy.NATIVE = WORK / "release/p844-native.exe"
    legacy.DEVELOP_DT = WORK / "p844-dt-develop.exe"
    legacy.DEVELOP_LX = WORK / "release/examples/p844_develop.exe"
    comparator = WORK / "p859-pixel-proof.exe"
    if comparator.exists():
        legacy.PERCEPTUAL_PROOF = comparator
    legacy.gate = gate
    legacy.before_sample = sample_guard
    for key in ("P845_FIXED_NATIVE", "P844_PROFILE", "P844_STAGE_TRACE", "P844_XTRANS_CONTEXT",
                "P859_EVENT_PROFILE", "LX_PIPELINE_PROBE", "LX_PIPELINE_PROBE_STAGE_TIMES",
                "LX_PIPELINE_PROBE_STAGE_TIMINGS", "LX_PIPELINE_PROBE_GPU_TIMINGS",
                "LX_FIT_TIMELINE", "RAYON_RS_NUM_CPUS", "P859_CPU_FIXTURE", "P859_CPU_MODULE"):
        os.environ.pop(key, None)
    os.environ["P859_UNPROFILED"] = "1"


def sample_guard():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    snapshot = kernel.CreateToolhelp32Snapshot
    snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    snapshot.restype = wintypes.HANDLE
    handle = snapshot(2, 0)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        entry = ProcessEntry()
        entry.size = ctypes.sizeof(entry)
        for read in (kernel.Process32FirstW, kernel.Process32NextW):
            read.argtypes = [wintypes.HANDLE, ctypes.POINTER(ProcessEntry)]
        if not kernel.Process32FirstW(handle, ctypes.byref(entry)):
            raise ctypes.WinError(ctypes.get_last_error())
        while True:
            if entry.image.casefold() == "league of legends.exe":
                raise matrix.MachineBusy("League of Legends.exe is running")
            if not kernel.Process32NextW(handle, ctypes.byref(entry)):
                if ctypes.get_last_error() != 18:  # ERROR_NO_MORE_FILES
                    raise ctypes.WinError(ctypes.get_last_error())
                break
    finally:
        kernel.CloseHandle(wintypes.HANDLE(handle))
    legacy.require_memory()


def wait_ready(log):
    deadline = time.monotonic() + 20 * 60
    while True:
        try:
            sample_guard()
            log.write(f"Background CPU load {legacy.require_idle_cpu():.2%}\n")
            log.flush()
            return
        except RuntimeError as error:
            if not isinstance(error, matrix.MachineBusy) and "background CPU load" not in str(error):
                raise
            log.write(f"{error}\n")
            log.flush()
            if time.monotonic() >= deadline:
                raise matrix.MachineBusy("CPU or game stayed busy for 20 minutes") from error
            time.sleep(15)


def retry_faults(call, log, faults):
    for attempt in range(9):
        try:
            return call()
        except (RuntimeError, subprocess.CalledProcessError) as error:
            message = (f"0x{error.returncode & 0xffffffff:08X}"
                       if isinstance(error, subprocess.CalledProcessError) else str(error))
            count = sum(message.count(code) for code in FAULTS)
            if not count:
                raise
            faults[0] += count
            log.write(f"Random fault attempt {attempt + 1}: {message}\n")
            log.flush()
            if attempt == 8:
                raise


def at_normal_speed(call, log):
    deadline = time.monotonic() + 20 * 60
    while True:
        wait_ready(log)
        try:
            processor.reference(log, HOME_DIR)
            return call()
        except processor.ReducedSpeed as error:
            log.write(f"Discarding complete row and repeating: {error}\n")
            log.flush()
            if time.monotonic() >= deadline:
                raise matrix.MachineBusy("processor speed stayed unsuitable for 20 minutes") from error
            time.sleep(15)


def signature(outcome):
    stdout = outcome[0]
    return tuple(matrix.records(key, stdout) for key in
                 ("P844_STEP", "P844_ROUTE", "P844_CONTEXT", "P844_CACHE", "P844_BOUNDARY"))


def measure(camera, backend, case, window, scratch, log, faults, seed_highlights=False, by_cpu=False):
    source = legacy.PHOTOS[camera]
    original = legacy.hash_file(source)
    photo = scratch / source.name
    log.write(f"RAW SHA-256 before {original}\n")
    try:
        shutil.copyfile(source, photo)
        if legacy.hash_file(photo) != original:
            raise RuntimeError("RAW snapshot hash differs")
        bounds = matrix.WINDOWS[window]
        retry_faults(lambda: matrix.execute(
            legacy, [legacy.DEVELOP_LX, "plan", photo, scratch, backend, case, *map(str, bounds)],
            "plan", log, "proof"), log, faults)
        if seed_highlights:
            xmp = scratch / "base.xmp"
            baseline, changed = re.subn(r'(darktable:operation="shadhi" darktable:enabled=")0(")',
                                        r'\g<1>1\2', xmp.read_text(encoding="utf-8"))
            if changed != 1:
                raise RuntimeError(f"expected one neutral disabled shadhi in the replay plan, got {changed}")
            xmp.write_text(baseline, encoding="utf-8")
            log.write("Shared Fit prime runs with shadhi enabled and neutral settings.\n")
        steps = [line.split() for line in (scratch / "steps.txt").read_text().splitlines()]
        distances = {}
        reference = retry_faults(lambda: matrix.prepare_reference(
            legacy, photo, scratch, case, backend, bounds, steps, log, distances), log, faults)
        if by_cpu:
            cpu = retry_faults(lambda: matrix.cpu_reference(
                legacy, photo, scratch, case, bounds, steps, log), log, faults)
            if reference is not None and matrix.records("P844_RAW", cpu) != matrix.records("P844_RAW", reference):
                raise RuntimeError("darktable CPU reference decoded a different mosaic")
        diagnostic = camera == "xt5" and backend == "gpu" and case in DETAIL and not by_cpu
        measured = {engine: [] for engine in ("dt", "lx")}
        memory_series = {engine: [] for engine in measured}
        evidence = []
        monitor = case in ("fit", "export-render")

        def pair(mode, order):
            return retry_faults(lambda: matrix.paired(
                legacy, photo, scratch, case, backend, bounds, mode, order, log,
                steps, reference, distances, memory=monitor and mode == "sample",
                strict=True, diagnostic_mismatch=diagnostic, by_cpu=by_cpu), log, faults)

        _, _, proof_notes, proof = pair("proof", ("dt", "lx"))
        evidence.extend(proof_notes)
        if any(matrix.records("P844_ROUTE", outcome[0]) for outcome in proof.values()):
            raise RuntimeError("native detail route processes a full frame and crops it. Matched detail extent is unproven")
        for index in range(7):
            order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
            log.write(f"Pair {index + 1}: {' then '.join(order)}\n")
            totals, peaks, notes, outcomes = processor.paired(
                log, f"Pair {index + 1}", lambda: pair("sample", order))
            for engine in order:
                if signature(outcomes[engine]) != signature(proof[engine]):
                    raise RuntimeError(f"{engine} timed ROI, route or cache differs from its proof")
                measured[engine].append(totals[engine])
                if monitor:
                    memory_series[engine].append(peaks[engine])
            evidence.extend(notes)
            sample_guard()
        summary = {engine: matrix.stats(values) for engine, values in measured.items()}
        mismatch = diagnostic and any("picture differs" in note or "departs from CPU" in note for note in evidence)
        status = "verified against CPU" if by_cpu else "not equal work" if mismatch else "verified"
        return dict(status=status, ns=summary,
                    samples_ns=measured, evidence=list(dict.fromkeys(evidence)),
                    memory={engine: {label: matrix.stats([peak[label] for peak in peaks])
                                     for label in peaks[0]}
                            for engine, peaks in memory_series.items() if peaks},
                    steps=steps)
    finally:
        final = legacy.hash_file(source)
        log.write(f"RAW SHA-256 after {final}\n")
        if final != original or (photo.exists() and legacy.hash_file(photo) != original):
            raise RuntimeError("RAW SHA-256 changed")


def times(values, divisor=1e6):
    return "/".join(f"{value / divisor:.3f}" for value in values)


def demosaic_verdict(row):
    dt, lx = (row["samples_ns"][engine] for engine in ("dt", "lx"))
    ratios = sorted(a / b for a, b in zip(lx, dt, strict=True))
    n = len(ratios)
    # Binomial interval for the median of the paired ratios, without assuming
    # a normal distribution. Direction and the report's gap rule are distinct.
    tail = lower = 0
    for k in range((n + 1) // 2):
        tail += comb(n, k)
        if 2 * tail / (2**n) > 0.05:
            break
        lower = k
    lo, hi = ratios[lower], ratios[-lower - 1]
    if lo > 1:
        verdict = "LUMINEXIS behind"
    elif hi < 1:
        verdict = "LUMINEXIS ahead"
    elif lo >= 0.97 and hi <= 1.03:
        verdict = "level within 3%"
    else:
        verdict = "ranges overlap"
    return f"{verdict}, 95% paired median interval {lo:.3f} to {hi:.3f} ({n} pairs)"


def save_json(path, data):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(data, indent=2), encoding="utf-8")
    temporary.replace(path)


def cache_mismatch(row, log):
    if row["backend"] != "gpu" or row["case"] not in matrix.EDITS or row["status"] != "verified":
        return None
    log = log.rsplit("Discarding complete row and repeating:", 1)[-1]
    count = len(row["steps"])
    for pair in re.split(r"(?m)^Pair \d+: (?:dt then lx|lx then dt)$", log)[1:]:
        clocks = matrix.records("P844_CACHE", pair)[-2 * count:]
        dt = [int(entry[1]) for entry in clocks if len(entry) == 3]
        lx = [entry[1].split()[-2:] for entry in clocks if len(entry) == 2]
        if len(dt) != count or len(lx) != count:
            return "cache evidence incomplete"
        if any(hit == 0 and state == lx[0] for hit, state in zip(dt[1:], lx[1:])):
            return "darktable missed the edit checkpoint while LUMINEXIS retained its uploaded mosaic and camera result"
    return None


def audit_actions(rows):
    checked = 0
    withheld = 0
    unusual = []
    for key, row in rows.items():
        if "ns" not in row:
            continue
        log = (HOME_DIR / row["log"]).read_text(encoding="utf-8")
        before = re.findall(r"(?m)^RAW SHA-256 before ([0-9a-f]{64})$", log)
        after = re.findall(r"(?m)^RAW SHA-256 after ([0-9a-f]{64})$", log)
        if not before or before != after:
            raise RuntimeError(f"{key}: source hashes are missing or differ")
        log = log.rsplit("Discarding complete row and repeating:", 1)[-1]
        pairs = re.split(r"(?m)^Pair \d+: (dt then lx|lx then dt)$", log)
        if pairs[1::2] != ["dt then lx", "lx then dt"] * 3 + ["dt then lx"]:
            raise RuntimeError(f"{key}: measured process order differs from the seven-pair plan")
        for pair in pairs[2::2]:
            if processor.COUNTER not in pair:
                raise RuntimeError(f"{key}: a timed pair lacks processor speed evidence")
            if matrix.records("P844_ROUTE", pair):
                raise RuntimeError(f"{key}: a timed process used an unmatched full-frame route")
            records = matrix.records("P844_STEP", pair)
            count = len(row["steps"])
            if len(records) < 2 * count or records[-2 * count:-count] != records[-count:]:
                raise RuntimeError(f"{key}: timed step parameters, ROI, scale, backend or workers differ")
            if row["backend"] == "gpu":
                adapters = matrix.records("P844_ADAPTER", pair)[-2:]
                if len(adapters) != 2 or not any(entry[0].endswith(" Vulkan") for entry in adapters):
                    raise RuntimeError(f"{key}: Vulkan adapter is missing in a timed pair")
                if legacy.adapter_id(adapters[0][0]) != legacy.adapter_id(adapters[1][0]):
                    raise RuntimeError(f"{key}: physical adapters differ")
        for engine in ("dt", "lx"):
            samples = [int(value) for value in re.findall(
                rf"(?m)^{engine} measured steps ns .* selected (\d+)$", log)]
            if samples != row["samples_ns"][engine] or matrix.stats(samples) != row["ns"][engine]:
                raise RuntimeError(f"{key}: retained clocks do not reproduce the published range")
        exclusion = cache_mismatch(row, log)
        if exclusion:
            withheld += 1
            print(f"{key} withheld. {exclusion}.", flush=True)
        elif row["status"] == "verified":
            ratio = row["ns"]["lx"][1] / row["ns"]["dt"][1]
            unusual.append((max(ratio, 1 / ratio), key, ratio))
        checked += 1
    print(f"Audited {checked} seven-pair action clocks against their logs. Withheld {withheld}.", flush=True)
    for _, key, ratio in sorted(unusual, reverse=True)[:3]:
        print(f"{key}: ratio {ratio:.3f}. {rows[key]['log']}", flush=True)


def archived_cpu_parity(rows):
    path = HOME_DIR / "whole-actions-stage1.json"
    if not path.exists():
        return []
    archive = json.loads(path.read_text(encoding="utf-8"))
    proof_pattern = r"(?m)^paired step (\d+) SHA-256 [0-9a-f]{64} ([0-9a-f]{64})$"
    results = []
    for key, row in rows.items():
        if (row["backend"] != "cpu" or not key.startswith("1080p/")
                or row["case"] not in ("fit", *DETAIL, "export-render") or key not in archive):
            continue
        old = archive[key]
        left, right = [re.findall(proof_pattern, (HOME_DIR / r["log"]).read_text(encoding="utf-8"))
                       for r in (old, row)]
        count = len(row.get("steps", old["steps"]))
        if len(left) >= count and len(right) >= count:
            equal = left[:count] == right[:count]
            results.append((key, count, equal))
    return results


def isolated(camera, scratch, log, faults, backend="cpu"):
    source = legacy.PHOTOS[camera]
    photo = scratch / source.name
    original = legacy.hash_file(source)
    log.write(f"RAW SHA-256 before {original}\n")
    try:
        shutil.copyfile(source, photo)
        if legacy.hash_file(photo) != original:
            raise RuntimeError("RAW snapshot hash differs")
        fixture = scratch / "mosaic.f32"

        def pair(index, order, mode):
            return retry_faults(lambda: legacy.run_pair(
                scratch, photo, fixture, f"{mode} {index}", order, mode, log,
                backend=backend, before_sample=sample_guard), log, faults)

        if backend == "gpu":
            sample_guard()
            try:
                pair(0, ("dt", "lx"), "proof")
                verified = True
            except subprocess.CalledProcessError as error:
                if error.returncode != 1:
                    raise
                verified = False
            log.flush()
            comparisons = re.findall(r"P844_RGB pixels=(\d+) unequal=\d+ over_1e-5=(\d+) max_abs=(\S+)",
                                     Path(log.name).read_text(encoding="utf-8"))
            if not comparisons:
                raise RuntimeError("missing standalone GPU comparison record")
            pixels, unequal, max_abs = comparisons[-1]
            return dict(status="proof verified" if verified else "picture differs",
                        pixels=int(pixels), over_linear=int(unequal), max_abs=float(max_abs))
        pair(0, ("dt", "lx"), "proof")
        samples = {engine: [] for engine in ("dt", "lx")}
        pair_count = 21 if camera == "xt5" else 7
        for index in range(pair_count):
            order = ("dt", "lx") if index % 2 == 0 else ("lx", "dt")
            durations = processor.paired(log, f"Pair {index + 1}",
                                         lambda: pair(index + 1, order, "sample"))
            for engine, duration in durations.items():
                samples[engine].append(duration)
            sample_guard()
        log.flush()
        comparisons = re.findall(r"P844_RGB pixels=(\d+) unequal=(\d+) over_1e-5=0 max_abs=(\S+)",
                                 Path(log.name).read_text(encoding="utf-8"))
        if len(comparisons) < pair_count + 1:
            raise RuntimeError("missing linear comparison record")
        return dict(status="verified", samples_ns=samples,
                    ns={engine: matrix.stats(series) for engine, series in samples.items()},
                    max_abs=max(float(error) for _, _, error in comparisons),
                    pixels=int(comparisons[-1][0]))
    finally:
        final = legacy.hash_file(source)
        log.write(f"RAW SHA-256 after {final}\n")
        if final != original or (photo.exists() and legacy.hash_file(photo) != original):
            raise RuntimeError("RAW SHA-256 changed")


def isolated_suite(cameras, retry_blocked, backend="cpu"):
    journal = GPU_DEMOSAIC_RECORD if backend == "gpu" else ISOLATED_RECORD
    rows = json.loads(journal.read_text(encoding="utf-8")) if journal.exists() else {}
    paths = [legacy.NATIVE, legacy.ORACLE]
    if backend == "gpu":
        paths.append(legacy.DEVELOP_LX)
    binaries = {path.name: legacy.hash_file(path) for path in paths}
    if any(row["binaries"] != binaries for row in rows.values()):
        raise RuntimeError("isolated benchmark binaries changed since the checkpoint")
    logs = Path(tempfile.mkdtemp(prefix="demosaic-", dir=HOME_DIR))
    for camera in cameras:
        if camera in rows and (rows[camera]["status"] != "blocked" or not retry_blocked):
            continue
        faults = [0]
        log_path = logs / f"{camera}.log"
        try:
            with log_path.open("w", encoding="utf-8") as log, gate("bench"):
                with tempfile.TemporaryDirectory(prefix="row-", dir=WORK) as directory:
                    try:
                        result = at_normal_speed(
                            lambda: isolated(camera, Path(directory), log, faults, backend), log)
                    except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                        if isinstance(error, matrix.MachineBusy):
                            raise
                        log.write(f"Blocked: {error}\n")
                        result = dict(status="blocked", reason=str(error))
            rows[camera] = dict(binaries=binaries, faults=faults[0],
                                log=log_path.relative_to(HOME_DIR).as_posix(), **result)
            save_json(journal, rows)
            report_rows = json.loads(RECORD.read_text(encoding="utf-8")) if RECORD.exists() else {}
            update_report(report_rows)
            print(f"{camera} isolated {backend.upper()} demosaic {result['status']} ({faults[0]} faults)", flush=True)
        except matrix.MachineBusy as error:
            print(f"{camera} isolated {backend.upper()} demosaic paused: {error}", flush=True)
            return 3
    return 0


def cpu_parity(cameras):
    previous = WORK / "p844_develop-stage1.exe"
    archive = json.loads((HOME_DIR / "whole-actions-stage1.json").read_text(encoding="utf-8"))
    expected, = {row["binaries"]["p844_develop.exe"] for row in archive.values()}
    if legacy.hash_file(previous) != expected:
        raise RuntimeError("the archived native executable does not match the Stage 1 ledger")
    current = legacy.DEVELOP_LX
    outputs = {}
    log_path = HOME_DIR / "stage2-cpu-parity.log"
    with gate("bench"), log_path.open("w", encoding="utf-8") as log:
        for camera in cameras:
            source = legacy.PHOTOS[camera]
            before = legacy.hash_file(source)
            log.write(f"{camera} RAW SHA-256 before {before}\n")
            with tempfile.TemporaryDirectory(prefix="parity-", dir=WORK) as directory:
                scratch = Path(directory)
                photo = scratch / source.name
                shutil.copyfile(source, photo)
                try:
                    if legacy.hash_file(photo) != before:
                        raise RuntimeError("RAW snapshot hash differs")
                    bounds = tuple(map(str, matrix.WINDOWS["1080p"]))
                    for case in ("fit", *DETAIL, "export-render"):
                        sample_guard()
                        faults = [0]

                        def replay(binary, mode):
                            return retry_faults(lambda: matrix.execute(
                                legacy, [binary, mode, photo, scratch, "cpu", case, *bounds],
                                f"{camera} {case} {binary.name} {mode}", log, "proof"), log, faults)[0]

                        replay(current, "plan")
                        count = len((scratch / "steps.txt").read_text().splitlines())
                        engines = {}
                        reference_work = None
                        for name, binary in (("base", previous), ("current", current)):
                            trace = replay(binary, "proof")
                            work = tuple(matrix.records(key, trace) for key in
                                         ("P844_RAW", "P844_STEP", "P844_BOUNDARY", "P844_CONTEXT"))
                            if reference_work is not None and reference_work != work:
                                raise RuntimeError(f"{camera} {case}: CPU work records differ")
                            reference_work = work
                            engines[name] = []
                            for step in range(count):
                                frame = scratch / f"lx-{step}.f32"
                                engines[name].append(legacy.hash_file(frame))
                                frame.unlink()
                        key = f"{camera}/{case}"
                        outputs[key] = dict(**engines, bit_identical=engines["base"] == engines["current"],
                                            faults=faults[0])
                        log.write(f"{key} {outputs[key]}\n")
                        log.flush()
                        save_json(PARITY_RECORD, dict(baseline=expected, current=legacy.hash_file(current),
                                                     rows=outputs))
                        print(key, "bit-identical" if outputs[key]["bit_identical"] else "differs", flush=True)
                finally:
                    after = legacy.hash_file(source)
                    log.write(f"{camera} RAW SHA-256 after {after}\n")
                    if before != after or legacy.hash_file(photo) != before:
                        raise RuntimeError("RAW SHA-256 changed")
    return 0 if all(row["bit_identical"] for row in outputs.values()) else 1


def build_native_driver(name, source, dependencies, profile="", source_dir="p859"):
    with gate("heavy"), tempfile.TemporaryDirectory(prefix=f"{name}-build-", dir=WORK) as tmp:
        manifest = Path(tmp) / "Cargo.toml"
        root = legacy.ROOT.as_posix()
        paths = "\n".join(f'{key} = {{ path = "{root}/{path}" }}'
                          for key, path in dependencies.items())
        manifest.write_text(f"""[package]
name = "{name}"
version = "0.1.0"
edition = "2024"
publish = false

[[bin]]
name = "{name}"
path = "{root}/bench/{source_dir}/{source}"

[dependencies]
lx-par = {{ path = "{root}/ports/lx-par" }}
{paths}
{profile}
""", encoding="utf-8")
        result = subprocess.run(
            ["cargo", "build", "--offline", "--release", "--manifest-path", manifest],
            env=legacy.environment(), cwd=legacy.ROOT, creationflags=legacy.NO_WINDOW,
            capture_output=True, text=True, errors="replace", timeout=590)
        sys.stderr.write(result.stdout + result.stderr)
        result.check_returncode()


def build_cpu_modules(points_only=False, parallel_compare=False):
    name = "cpu-points" if points_only else "cpu-modules"
    legacy.DEVELOP_DT = WORK / f"p859-dt-{name}.exe"
    legacy.build(develop_only=True, cpu_module_probe=True, parallel_compare=parallel_compare)
    if not points_only:
        with gate("heavy"):
            legacy.run(["cargo", "build", "--offline", "--locked", "--release", "-p", "lx-pipe",
                        "--example", "p844_develop"], env=legacy.environment(), cwd=legacy.ROOT / "luminexis")
    ports = tuple(f"lx-op-{op}" for op in (
        "rawprepare", "temperature", "sigmoid", "exposure", "colorout", "colorin",
        "channelmixerrgb", "colorbalancergb", "highlights", "finalscale", "filmicrgb",
        "colorequal", "atrous", "bilat", "hazeremoval", "sharpen", "shadhi",
        "agx", "basecurve", "rgbcurve", "toneequal",
    ))
    build_native_driver(f"p859-{name}", "cpu_module.rs", {port: f"ports/{port}" for port in ports})


def cpu_cache_check():
    build_native_driver("p859-cache-check", "cache_check.rs",
                        {"lx-pipe": "luminexis/crates/lx-pipe", "lx-history": "luminexis/crates/lx-history"},
                        'sha2 = "0.10"\nbytemuck = "1"\n\n'
                        '[profile.release.package.lx-op-colorbalancergb]\ncodegen-units = 1')
    record = {}
    with gate("bench"), tempfile.TemporaryDirectory(prefix="cache-check-", dir=WORK) as directory, (
        HOME_DIR / "stage2-cache-check.log"
    ).open("w", encoding="utf-8") as log:
        paths = {camera: legacy.PHOTOS[camera] for camera in ("xt5", "d750")}
        hashes = {camera: legacy.hash_file(path) for camera, path in paths.items()}
        copies = {camera: Path(directory) / path.name for camera, path in paths.items()}
        try:
            for camera, path in paths.items():
                shutil.copyfile(path, copies[camera])
                if legacy.hash_file(copies[camera]) != hashes[camera]:
                    raise RuntimeError("RAW snapshot hash differs")
                log.write(f"{camera} RAW SHA-256 before {hashes[camera]}\n")
            for threads in (1, 8, 32):
                sample_guard()
                faults = [0]

                def replay():
                    result = subprocess.run(
                        [WORK / "release/p859-cache-check.exe", *copies.values()],
                        capture_output=True, text=True, errors="replace", timeout=590,
                        creationflags=legacy.NO_WINDOW,
                        env=dict(legacy.environment(), LX_THREADS=str(threads)))
                    log.write(result.stdout + result.stderr)
                    log.flush()
                    result.check_returncode()
                    return result.stdout

                output = retry_faults(replay, log, faults)
                workers, hashes_by_check = legacy.record("P859_CACHE_CHECK", output)
                if int(workers) != threads:
                    raise RuntimeError("cache check ran with an unexpected worker count")
                record[workers] = dict(hashes=hashes_by_check.split(","), faults=faults[0])
        finally:
            for camera, path in paths.items():
                after = legacy.hash_file(path)
                log.write(f"{camera} RAW SHA-256 after {after}\n")
                if after != hashes[camera] or legacy.hash_file(copies[camera]) != after:
                    raise RuntimeError("RAW SHA-256 changed")
    save_json(HOME_DIR / "stage2-cache-check.json", record)
    if len({tuple(row["hashes"]) for row in record.values()}) != 1:
        raise RuntimeError("CPU cache check outputs differ at 1, 8 and 32 workers")
    return 0


def cpu_module_row(operation, camera, case, executable, scratch, log, faults):
    source = legacy.PHOTOS[camera]
    original = legacy.hash_file(source)
    photo = scratch / source.name
    try:
        shutil.copyfile(source, photo)
        if legacy.hash_file(photo) != original:
            raise RuntimeError("RAW snapshot hash differs")
        log.write(f"RAW SHA-256 before {original}\n")
        bounds = matrix.WINDOWS["1080p"]
        plan_case = "export-render" if case == "export-half" else case
        retry_faults(lambda: matrix.execute(
            legacy, [legacy.DEVELOP_LX, "plan", photo, scratch, "cpu", plan_case, *map(str, bounds)],
            "plan", log, "proof"), log, faults)
        module = operation.split("-")[0]
        if case == "export-half":
            path = scratch / "steps.txt"
            x, y, width, height, _, op, params = path.read_text().split()
            path.write_text(f"{x} {y} {int(width) // 2} {int(height) // 2} 3f000000 {op} {params}\n")
        if operation == "exposure-active":
            edits = scratch / "edits"
            edits.mkdir(exist_ok=True)
            retry_faults(lambda: matrix.execute(
                legacy, [legacy.DEVELOP_LX, "plan", photo, edits, "cpu", "exposure", *map(str, bounds)],
                "active exposure plan", log, "proof"), log, faults)
            settings = (edits / "steps.txt").read_text().splitlines()[1].split()[5:]
            if settings[:1] != ["exposure"]:
                raise RuntimeError("active exposure plan did not contain an edit")
            path = scratch / "steps.txt"
            geometry = path.read_text().splitlines()[0].split()[:5]
            path.write_text(" ".join(geometry + settings) + "\n")
        commands = matrix.commands_for(legacy, photo, scratch, case, "cpu", bounds, "proof")
        fixture = scratch / "raw-stage.bin"
        anchor = scratch / "raw-stage-proof.bin"

        def darktable(output):
            sample_guard()
            output.unlink(missing_ok=True)
            os.environ["P859_CPU_FIXTURE"] = str(output)
            os.environ["P859_CPU_MODULE"] = module
            os.environ["P859_OPPOSED_CACHE"] = "reuse" if operation == "highlights-reuse" else "compute"
            try:
                result = retry_faults(lambda: matrix.execute(
                    legacy, commands["dt"], f"{operation} darktable", log, "proof"), log, faults)
            finally:
                os.environ.pop("P859_CPU_FIXTURE")
                os.environ.pop("P859_CPU_MODULE")
                os.environ.pop("P859_OPPOSED_CACHE")
            matches = matrix.records("P859_CPU_MODULE", result[0])
            if len(matches) != 1 or matches[0][0] != module or not output.exists():
                raise RuntimeError(f"darktable did not capture one untiled {operation} call")
            (_, width, height, scale, elapsed, region_in, region_out), = matches
            if module == "highlights":
                evidence = re.search(r"P859_OPPOSED_WARMUP\n(.*?)P859_OPPOSED_CHECK\n(.*?)P859_OPPOSED_END",
                                     result[0], re.S)
                if (not evidence or "opposed chroma" not in evidence[1]
                        or ("opposed chroma" in evidence[2]) != (case != "fit")):
                    raise RuntimeError("shipped opposed miss-only log did not verify the cache transition")
            return ((int(width), int(height), struct.unpack(">f", bytes.fromhex(scale))[0]),
                    int(elapsed), (region_in, region_out))

        def native():
            sample_guard()
            result = retry_faults(lambda: matrix.execute(
                legacy, [executable, module, anchor, case],
                f"{operation} LUMINEXIS", log, "proof"), log, faults)
            width, height, scale, elapsed, unequal, error = legacy.record(
                "P859_CPU_MODULE_NATIVE", result[0])
            if module == "highlights":
                condition, _, _ = legacy.record("P859_OPPOSED_NATIVE", result[0])
                if condition != ("reuse" if operation == "highlights-reuse" else "compute"):
                    raise RuntimeError("native opposed cache condition differs")
            return (int(width), int(height), struct.unpack(">f", bytes.fromhex(scale))[0]), int(elapsed), int(unequal), float(error)

        roi, _, regions = darktable(anchor)
        digest = legacy.hash_file(anchor)
        samples = {engine: [] for engine in ("dt", "lx")}
        differences = []
        for index in range(7):
            def pair():
                if index % 2:
                    native_sample = native()
                    darktable_sample = darktable(fixture)
                else:
                    darktable_sample = darktable(fixture)
                    native_sample = native()
                return darktable_sample, native_sample

            dt, lx = processor.paired(log, f"{operation} pair {index + 1}", pair)
            sample_guard()
            if dt[0] != roi or lx[0] != roi or dt[2] != regions or legacy.hash_file(fixture) != digest:
                raise RuntimeError(f"{operation} capture ROI, parameters, input or reference output changed")
            samples["dt"].append(dt[1])
            samples["lx"].append(lx[1])
            differences.append(lx[2:])
        return dict(status="verified", roi=roi, regions=regions, capture_sha256=digest, samples_ns=samples,
                    ns={key: matrix.stats(values) for key, values in samples.items()},
                    unequal=max(result[0] for result in differences),
                    max_abs=max(result[1] for result in differences))
    finally:
        after = legacy.hash_file(source)
        log.write(f"RAW SHA-256 after {after}\n")
        if after != original or (photo.exists() and legacy.hash_file(photo) != original):
            raise RuntimeError("RAW SHA-256 changed")


def cpu_module_cases():
    for op in ("rawprepare", "temperature", "highlights", "highlights-reuse", "exposure",
               "exposure-active", "colorin", "channelmixerrgb", "colorbalancergb", "sigmoid", "colorout", "finalscale"):
        cameras = ("d750", "xt5") if op in ("rawprepare", "temperature", "highlights", "highlights-reuse", "finalscale") else ("d750",)
        routes = {"highlights-reuse": ("fit",), "finalscale": ("fit", "export-half")}.get(op, ("fit", "export-render"))
        for camera in cameras:
            for route in routes:
                yield op, camera, route


def write_cpu_module_report(rows):
    verified = sum(row["status"] == "verified" for row in rows.values())
    case_count = sum(1 for _ in cpu_module_cases())
    lines = [
        "# P8-62 — default-pipe CPU modules against darktable 5.6.2",
        "",
        "Seven alternating pairs per verified row, with 32 workers configured and gate, processor and fault evidence in the row logs.",
        "Times are min / median / max in ms. Verdicts use the paired median interval. The proof ceiling is 1e-5.",
        "Each verified pair matched the anchor hash over the captured regions, parameters, input and reference output.",
        "Color Input is compared after both Lab outputs are converted to linear Rec.2020. Four-lane proofs compare RGB.",
        "",
        "| Module | Camera | Route | Input → output region (x,y,w,h@scale) | darktable | LUMINEXIS | Verdict | Max linear error |",
        "| --- | --- | --- | --- | ---: | ---: | --- | ---: |",
    ]
    blockers = {}
    for op, camera, route in cpu_module_cases():
        key = f"{op}/{camera}/{route}"
        row = rows.get(key, {"status": "blocked", "reason": "Run did not reach this row"})
        label = {"fit": "1080p Fit", "export-render": "Full export", "export-half": "50% export"}[route]
        captured = row.get("regions", ())
        if not captured and "log" in row:
            log = (HOME_DIR / row["log"]).read_text(encoding="utf-8")
            records = matrix.records("P859_CPU_MODULE", log)
            if records:
                captured = records[0][-2:]
        regions = " → ".join(f"{rect}@{float.fromhex(scale):.5g}"
                             for rect, scale in (roi.split("@") for roi in captured)) or "—"
        if row["status"] == "verified":
            left, right = (" / ".join(f"{value / 1e6:.3f}" for value in row["ns"][engine])
                           for engine in ("dt", "lx"))
            verdict = demosaic_verdict(row).replace(" (7 pairs)", "")
            lines.append(f"| {op} | {camera} | {label} | {regions} | {left} | {right} | {verdict} | {row['max_abs']:.3g} |")
        else:
            reason = row["reason"].splitlines()[0].strip()
            error = re.search(r"max linear error ([\deE.+-]+)", reason)
            blocker = blockers.setdefault(reason, len(blockers) + 1)
            lines.append(f"| {op} | {camera} | {label} | {regions} | — | — | Blocked ({blocker}) | {error[1] if error else '—'} |")
    lines += ["", "## Blockers", ""]
    lines += [f"{index}. {reason}" for reason, index in blockers.items()] or ["None."]
    lines += [
        "",
        "## Opposed highlights",
        "",
        "Fit has compute and reuse rows. The FULL oracle primes a different clip key for compute and the same key for reuse.",
        "Both engines compute on export. The shipped module only saves chrominance on FULL pipes. The driver checks its native cache key before and after timing.",
        "The shipped miss-only diagnostic checks the oracle warmup and a separate post-timing call. The oracle restores its descriptor and chroma before timing.",
        "",
        "## Verification and speed gaps",
        "",
        f"{verified} verified rows out of {case_count}. Original and snapshot SHA-256 checks are logged per attempted row.",
        "`python bench/p859/run.py build-cpu-modules` builds the offline release drivers. `python bench/p859/run.py cpu-modules` runs or replays the table.",
    ]
    notes = HOME_DIR / "report-notes.txt"
    if notes.exists():
        lines.extend(notes.read_text(encoding="utf-8").strip().splitlines())
    lines += [
        "", "## Proposed STATUS row", "",
        f"P8-62 | {verified}/{case_count} isolated CPU rows verified against darktable 5.6.2. Fit resizes during demosaic.",
        "", "## Proposed README text", "",
        "The CPU benchmark compares isolated default-pipe operations with darktable 5.6.2 on Nikon D750 and Fujifilm X-T5 RAWs, including opposed reconstruction and 50% export scaling.",
    ]
    MODULE_REPORT.write_text("\n".join(lines) + "\n", encoding="utf-8")


def cpu_module_suite(retry_blocked, points_only=False):
    name = "cpu-points" if points_only else "cpu-modules"
    legacy.DEVELOP_DT = WORK / f"p859-dt-{name}.exe"
    executable = WORK / "release" / f"p859-{name}.exe"
    binaries = {path.name: legacy.hash_file(path) for path in
                (legacy.DEVELOP_DT, legacy.DEVELOP_LX, executable)}
    rows = json.loads(CPU_MODULE_RECORD.read_text(encoding="utf-8")) if CPU_MODULE_RECORD.exists() else {}
    cases = list(cpu_module_cases())
    if points_only:
        cases = [case for case in cases if case[0] in ("exposure", "exposure-active", "colorout")]
    operations = {case[0] for case in cases}
    if any(row["binaries"] != binaries for key, row in rows.items() if key.split("/")[0] in operations):
        raise RuntimeError("CPU module benchmark binaries changed since the checkpoint")
    logs = None
    for operation, camera, case in cases:
        key = f"{operation}/{camera}/{case}"
        if key in rows and (rows[key]["status"] != "blocked" or not retry_blocked):
            continue
        if logs is None:
            logs = Path(tempfile.mkdtemp(prefix="cpu-modules-", dir=HOME_DIR))
        faults = [0]
        path = logs / f"{operation}-{camera}-{case}.log"
        try:
            with path.open("w", encoding="utf-8") as log, gate("bench"), (
                tempfile.TemporaryDirectory(prefix="cpu-modules-", dir=WORK)
            ) as directory:
                try:
                    if operation == "finalscale" and case == "fit":
                        raise RuntimeError("native Fit scales at demosaic and skips finalscale")
                    result = at_normal_speed(
                        lambda: cpu_module_row(operation, camera, case, executable, Path(directory), log, faults),
                        log)
                except (RuntimeError, OSError, ValueError, subprocess.SubprocessError) as error:
                    if isinstance(error, matrix.MachineBusy):
                        raise
                    reason = str(error)
                    evidence = re.findall(r'RAW module output differs, max linear error [\deE.+-]+',
                                          path.read_text(encoding="utf-8"))
                    if evidence:
                        reason = evidence[-1]
                    result = dict(status="blocked", reason=reason)
            rows[key] = dict(binaries=binaries, faults=faults[0],
                             log=path.relative_to(HOME_DIR).as_posix(), **result)
            save_json(CPU_MODULE_RECORD, rows)
            if not points_only:
                write_cpu_module_report(rows)
            print(f"{key} {result['status']} ({faults[0]} faults) {result.get('reason', '')}", flush=True)
        except matrix.MachineBusy as error:
            print(f"{key} paused: {error}", flush=True)
            if not points_only:
                write_cpu_module_report(rows)
            return 3
    if not points_only:
        write_cpu_module_report(rows)
    return 0


def native_sharpen_row(backend, route, scratch, log, faults):
    source = legacy.PHOTOS["d750"]
    before = legacy.hash_file(source)
    photo = scratch / source.name
    try:
        shutil.copyfile(source, photo)
        if legacy.hash_file(photo) != before:
            raise RuntimeError("RAW snapshot hash differs")
        log.write(f"RAW SHA-256 before {before}\n")
        sample_guard()
        output, _, _ = processor.paired(log, f"{backend} sharpening series", lambda: retry_faults(
            lambda: matrix.execute(legacy, [WORK / "release/p859-sharpen.exe", photo, route, backend],
                                   f"sharpen {route} {backend}", log, "proof"), log, faults))
        sample_guard()
        width, height, scale, input_hash = legacy.record("P859_SHARPEN_INPUT", output)
        digest, boundary = legacy.record("P859_SHARPEN_OUTPUT", output)
        samples = [int(line[0]) for line in matrix.records("P859_SHARPEN_NS", output)]
        if len(samples) != 7 or min(samples) <= 0:
            raise RuntimeError("sharpening did not return seven positive clocks")
        transfers = matrix.records("P859_SHARPEN_TRANSFERS", output)
        adapters = matrix.records("P859_SHARPEN_ADAPTER", output)
        if backend == "gpu" and (len(adapters) != 1 or not adapters[0][0].endswith(" Vulkan")
                                 or len(transfers) != 1):
            raise RuntimeError("Vulkan adapter or transfer evidence was missing")
        return dict(status="verified", width=int(width), height=int(height),
                    scale=struct.unpack(">f", bytes.fromhex(scale))[0], input_sha256=input_hash,
                    output_sha256=digest, boundary=boundary, ns=matrix.stats(samples),
                    samples_ns=samples, transfers=transfers)
    finally:
        after = legacy.hash_file(source)
        log.write(f"RAW SHA-256 after {after}\n")
        if after != before or (photo.exists() and legacy.hash_file(photo) != before):
            raise RuntimeError("RAW SHA-256 changed")


def native_sharpen_suite(retry_blocked):
    build_native_driver("p859-sharpen", "sharpen.rs", {"lx-pipe": "luminexis/crates/lx-pipe"},
                        'sha2 = "0.10"\nbytemuck = "1"\n\n'
                        '[profile.release.package.lx-op-colorbalancergb]\ncodegen-units = 1')
    rows = json.loads(SHARPEN_RECORD.read_text(encoding="utf-8")) if SHARPEN_RECORD.exists() else {}
    binary = legacy.hash_file(WORK / "release/p859-sharpen.exe")
    if any(row["binary"] != binary for row in rows.values()):
        raise RuntimeError("sharpening driver changed since the checkpoint")
    logs = Path(tempfile.mkdtemp(prefix="native-sharpen-", dir=HOME_DIR))
    for route in ("fit", "full"):
        for backend in ("cpu", "gpu"):
            key = f"d750/{route}/{backend}"
            if key in rows and (rows[key]["status"] != "blocked" or not retry_blocked):
                continue
            path = logs / f"{route}-{backend}.log"
            faults = [0]
            try:
                with gate("bench"), path.open("w", encoding="utf-8") as log, (
                    tempfile.TemporaryDirectory(prefix="native-sharpen-", dir=WORK)
                ) as directory:
                    try:
                        result = at_normal_speed(
                            lambda: native_sharpen_row(backend, route, Path(directory), log, faults), log)
                    except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                        if isinstance(error, matrix.MachineBusy):
                            raise
                        result = dict(status="blocked", reason=str(error))
            except matrix.MachineBusy as error:
                print(f"{key} sharpening paused: {error}", flush=True)
                return 3
            rows[key] = dict(binary=binary, faults=faults[0],
                             log=path.relative_to(HOME_DIR).as_posix(), **result)
            save_json(SHARPEN_RECORD, rows)
            update_report(json.loads(RECORD.read_text(encoding="utf-8")))
            print(f"{key} sharpening {result['status']} ({faults[0]} faults)", flush=True)
    return 0


def step_text(output, step):
    for block in re.split(r"(?m)^P844_BEGIN\t", output)[1:]:
        index, _, body = block.partition("\n")
        if index.strip() == str(step):
            return body
    return ""


def cpu_wall_group(outcomes, step, totals):
    dt = step_text(outcomes["dt"][0], step)
    lx = step_text(outcomes["lx"][1], step)
    native = re.search(r"lx-pipe stage (\w+)-through-colorout (\d+)x(\d+) ([\d.]+) ms", lx)
    if native is None:
        return None
    first, width, height, native_ms = native.groups()
    _, _, _, roi, modules = matrix.records("P844_STEP", outcomes["lx"][0])[step]
    if roi.split(",")[2:4] != [width, height]:
        return None
    sequence = [module.split(":")[0] for module in modules.split(",")]
    members = sequence[sequence.index(first):sequence.index("colorout") + 1]
    # Only consecutive, CPU-executed darktable stages qualify for the strip group.
    stages = re.findall(r"\[dev_pixelpipe\] took ([\d.]+) secs .* processed `([^']+)' on CPU", dt)
    names = [name for _, name in stages]
    if any(names.count(member) != 1 for member in members):
        return None
    start = names.index(first)
    if names[start:start + len(members)] != members:
        return None
    elapsed = dict(dt=sum(float(seconds) * 1000 for seconds, _ in stages[start:start + len(members)]),
                   lx=float(native_ms))
    if any(elapsed[engine] > totals[engine] / 1e6 for engine in elapsed):
        return None
    return dict(members=members, ms=elapsed)


def cpu_export_wall_group(log, totals):
    """Combine the point walk and terminal clock where the Lab handoff differs."""
    point = re.findall(r"lx-pipe stage points-through-finalscale (\d+) pixels, 7 steps, ([\d.]+) ms", log)
    terminal = re.findall(r"lx-pipe stage colorout (\d+)x(\d+) ([\d.]+) ms", log)
    if len(point) != 1 or len(terminal) != 1:
        return None
    (pixels, point_ms), = point
    (width, height, terminal_ms), = terminal
    if int(width) * int(height) != int(pixels):
        return None
    work = matrix.records("P844_STEP", log)[-2:]
    if len(work) != 2 or work[0] != work[1] or work[0][3].split(",")[2:4] != [width, height]:
        return None
    sequence = [item.split(":")[0] for item in work[0][4].split(",")]
    members = ["exposure", "colorin", "channelmixerrgb", "colorbalancergb",
               "sigmoid", "finalscale", "colorout"]
    if sequence[-len(members):] != members:
        return None
    stages = re.findall(r"\[dev_pixelpipe\] took ([\d.]+) secs .* \[export\] processed `([^']+)' on CPU", log)
    suffix = stages[-len(members):]
    if [name for _, name in suffix] != members:
        return None
    elapsed = dict(dt=sum(float(seconds) * 1000 for seconds, _ in suffix),
                   lx=float(point_ms) + float(terminal_ms))
    if any(elapsed[engine] > totals[engine] / 1e6 for engine in elapsed):
        return None
    return dict(members=members, ms=elapsed)


def profile_action(camera, backend, case, scratch, log, faults):
    source = legacy.PHOTOS[camera]
    photo = scratch / source.name
    before = legacy.hash_file(source)
    log.write(f"RAW SHA-256 before {before}\n")
    try:
        shutil.copyfile(source, photo)
        if legacy.hash_file(photo) != before:
            raise RuntimeError("RAW snapshot hash differs")
        bounds = matrix.WINDOWS["1080p"]
        plan = [legacy.DEVELOP_LX, "plan", photo, scratch, backend, case, *map(str, bounds)]
        retry_faults(lambda: matrix.execute(legacy, plan, "plan", log, "proof"), log, faults)
        steps = [line.split() for line in (scratch / "steps.txt").read_text().splitlines()]
        distances = {}
        reference = retry_faults(lambda: matrix.prepare_reference(
            legacy, photo, scratch, case, backend, bounds, steps, log, distances), log, faults)
        step = 1 if case == "exposure" else len(steps) - 1

        def pair(mode, order):
            return retry_faults(lambda: matrix.paired(
                legacy, photo, scratch, case, backend, bounds, mode, order, log,
                steps, reference, distances, strict=True, edit_step=step), log, faults)

        _, _, _, proof = pair("proof", ("dt", "lx"))
        if any(matrix.records("P844_ROUTE", outcome[0]) for outcome in proof.values()):
            raise RuntimeError("native full-frame crop prevents matched stage accounting")
        normal, _, _, unprofiled = processor.paired(
            log, "Unprofiled pair", lambda: pair("sample", ("dt", "lx")))
        os.environ.pop("P859_UNPROFILED")
        os.environ["P844_PROFILE"] = "1"
        if backend == "gpu":
            os.environ["P859_EVENT_PROFILE"] = "1"
        try:
            profiled, _, notes, instrumented = processor.paired(
                log, "Profiled pair", lambda: pair("sample", ("lx", "dt")))
        finally:
            os.environ.pop("P844_PROFILE")
            os.environ.pop("P859_EVENT_PROFILE", None)
            os.environ["P859_UNPROFILED"] = "1"
        for engine in proof:
            if signature(proof[engine]) != signature(unprofiled[engine]) or (
                    signature(proof[engine]) != signature(instrumented[engine])):
                raise RuntimeError(f"{engine} profiler changed the ROI, route or cache signature")
        sample_guard()
        group = cpu_wall_group(instrumented, step, profiled) if backend == "cpu" else None
        return dict(status="endpoint verified", unprofiled_ns=normal, profiled_ns=profiled,
                    notes=notes, selected_step=step, wall_group=group)
    finally:
        final = legacy.hash_file(source)
        log.write(f"RAW SHA-256 after {final}\n")
        if final != before or (photo.exists() and legacy.hash_file(photo) != before):
            raise RuntimeError("RAW SHA-256 changed")


def profile_suite(args):
    legacy.DEVELOP_DT = WORK / "p859-dt-profile.exe"
    rows = json.loads(PROFILE_RECORD.read_text(encoding="utf-8")) if PROFILE_RECORD.exists() else {}
    binaries = {path.name: legacy.hash_file(path) for path in (legacy.DEVELOP_DT, legacy.DEVELOP_LX)}
    if any(row["binaries"] != binaries for row in rows.values()):
        raise RuntimeError("profiler binaries changed since the checkpoint")
    logs = Path(tempfile.mkdtemp(prefix="profile-", dir=HOME_DIR))
    cases = [case for case in args.cases if case in ("fit", "exposure", "zoom", "export-render")]
    for backend in args.backends:
        for camera in args.cameras:
            for case in cases:
                key = "/".join((backend, camera, case))
                if key in rows and (rows[key]["status"] != "blocked" or not args.retry_blocked):
                    continue
                faults = [0]
                log_path = logs / f"{backend}-{camera}-{case}.log"
                try:
                    with log_path.open("w", encoding="utf-8") as log, gate("bench"):
                        with tempfile.TemporaryDirectory(prefix="row-", dir=WORK) as directory:
                            try:
                                result = at_normal_speed(
                                    lambda: profile_action(camera, backend, case, Path(directory), log, faults), log)
                            except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                                if isinstance(error, matrix.MachineBusy):
                                    raise
                                log.write(f"Blocked: {error}\n")
                                result = dict(status="blocked", reason=str(error))
                    rows[key] = dict(binaries=binaries, faults=faults[0],
                                     log=log_path.relative_to(HOME_DIR).as_posix(), **result)
                    save_json(PROFILE_RECORD, rows)
                    whole_rows = json.loads(RECORD.read_text(encoding="utf-8")) if RECORD.exists() else {}
                    update_report(whole_rows)
                    print(f"{key} profiler {result['status']} ({faults[0]} faults)", flush=True)
                except matrix.MachineBusy as error:
                    print(f"{key} profiler paused: {error}", flush=True)
                    return 3
    return 0


def update_report(rows):
    report = REPORT.read_text(encoding="utf-8-sig")
    gaps = []
    exclusions = {key: reason for key, row in rows.items()
                  if row["status"] == "verified" and row["backend"] == "gpu" and row["case"] in matrix.EDITS
                  if (reason := cache_mismatch(row, (HOME_DIR / row["log"]).read_text(encoding="utf-8")))}
    verified = sum(row["status"] == "verified" for row in rows.values()) - len(exclusions)
    diagnostic = sum(row["status"] == "not equal work" for row in rows.values())
    blocked = sum(row["status"] == "blocked" for row in rows.values())
    expected = len(CAMERAS) * 2 * (2 * len(CASES) - 1)
    table = [f"Of {expected} requested rows, {verified} passed, {diagnostic} have unequal pictures, "
             f"{blocked} were blocked, {len(exclusions)} failed cache review and "
             f"{expected - len(rows)} remain unattempted.",
             f"The 1080p group, including sensor-size export, has "
             f"{sum(key.startswith('1080p/') for key in rows)}/{len(CAMERAS) * 2 * len(CASES)} "
             f"recorded dispositions. The 4K group has "
             f"{sum(key.startswith('4k/') for key in rows)}/{len(CAMERAS) * 2 * (len(CASES) - 1)}.",
             "Each cell gives min/median/max in ms or MiB. Log paths are relative to the task directory.",
             "", "| Camera | Backend | Window | Action | darktable ms | LUMINEXIS ms | LX / DT | Proof / disposition |",
             "| --- | --- | --- | --- | ---: | ---: | ---: | --- |"]
    mem = ["", "| Camera | Backend | Window | Action | Peak (MiB) | darktable | LUMINEXIS |",
           "| --- | --- | --- | --- | --- | ---: | ---: |"]
    for key, row in rows.items():
        names = [row[key] for key in ("camera", "backend", "window", "case")]
        dt_text = lx_text = ratio_text = "—"
        note = row.get("reason", row["status"]).replace("\n", " ").replace("|", "/")
        if key in exclusions:
            note = "Withheld after audit. " + exclusions[key]
        elif "ns" in row:
            dt, lx = row["ns"]["dt"], row["ns"]["lx"]
            dt_text, lx_text = times(dt), times(lx)
            evidence = "\n".join(row["evidence"])
            linear = re.findall(r"\bmax_(?:abs|linear)=([0-9.eE+-]+)", evidence)
            perceptual = re.findall(r"P844_DE2000 pixels=\d+ max=([0-9.eE+-]+)", evidence)
            if linear:
                note += f", max linear {max(map(float, linear)):.6g}"
            if perceptual:
                note += f", max ΔE2000 {max(map(float, perceptual)):.6g}"
            if row["status"] == "verified":
                ratio = lx[1] / dt[1]
                ratio_text = f"{ratio:.3f}"
                gap = lx[1] - dt[1]
                spread = max(dt[2] - dt[0], lx[2] - lx[0])
                if ratio > 1.03 and gap > spread:
                    gaps.append((gap / 1e6, " ".join(names), ratio))
                if any(hi - lo > 0.15 * median for lo, median, hi in (dt, lx)):
                    note += " (wide min–max range)"
        if row.get("neutral_highlights_prime"):
            note += ". Neutral Highlights enabled during both Fit primes"
        table.append("| " + " | ".join([*names, dt_text, lx_text, ratio_text,
                      f"{note}. [{row['faults']} faults] `{row['log']}`"]) + " |")
        if row.get("memory") and row["status"] == "verified" and key not in exclusions:
            for label, values in row["memory"]["dt"].items():
                mem.append("| " + " | ".join([*names, label, times(values, 2**20),
                           times(row["memory"]["lx"][label], 2**20)]) + " |")
    isolated_table = ["| Camera | CPU method | darktable ms | LUMINEXIS ms | Max linear error | Log |",
                      "| --- | --- | ---: | ---: | ---: | --- |"]
    if ISOLATED_RECORD.exists():
        isolated_rows = json.loads(ISOLATED_RECORD.read_text(encoding="utf-8"))
        for camera, row in isolated_rows.items():
            method = "Markesteijn 1-pass" if camera == "xt5" else "RCD"
            if row["status"] == "verified":
                dt, lx = row["ns"]["dt"], row["ns"]["lx"]
                isolated_table.append(f"| {camera} | {method} | {times(dt)} | {times(lx)} | "
                                      f"{row['max_abs']:.8g} over {row['pixels']} pixels | "
                                      f"{demosaic_verdict(row)}. `{row['log']}` |")
                gap = lx[1] - dt[1]
                ratio = lx[1] / dt[1]
                if ratio > 1.03 and gap > max(dt[2] - dt[0], lx[2] - lx[0]):
                    gaps.append((gap / 1e6, f"{camera} isolated CPU {method}", ratio))
            else:
                isolated_table.append(f"| {camera} | {method} | — | — | {row['reason']} | `{row['log']}` |")
    if CPU_MODULE_RECORD.exists():
        isolated_table.extend(["", "| Module / camera / CPU route | Stage ROI | darktable ms | "
                                   "LUMINEXIS ms | Proof / disposition |",
                               "| --- | --- | ---: | ---: | --- |"])
        for key, row in json.loads(CPU_MODULE_RECORD.read_text(encoding="utf-8")).items():
            if row["status"] != "verified":
                reason = row["reason"].replace("|", "/").replace("\n", " ")
                isolated_table.append(f"| {key} | — | — | — | {reason}. `{row['log']}` |")
                continue
            dt, lx = row["ns"]["dt"], row["ns"]["lx"]
            width, height, scale = row["roi"]
            isolated_table.append(f"| {key} | {width} × {height}, scale {scale:.7g} | {times(dt)} | "
                                  f"{times(lx)} | max linear {row['max_abs']:.6g}, "
                                  f"{row['unequal']} unequal samples. `{row['log']}` |")
            gap = lx[1] - dt[1]
            if lx[1] > 1.03 * dt[1] and gap > max(dt[2] - dt[0], lx[2] - lx[0]):
                gaps.append((gap / 1e6, f"{key} CPU", lx[1] / dt[1]))
    if SHARPEN_RECORD.exists():
        isolated_table.extend(["", "| Four-control sharpening | Stage ROI | LUMINEXIS ms | Scope / status |",
                               "| --- | --- | ---: | --- |"])
        for key, row in json.loads(SHARPEN_RECORD.read_text(encoding="utf-8")).items():
            if row["status"] == "verified":
                roi = f"{row['width']} × {row['height']}, scale {row['scale']:.7g}"
                disposition = "no darktable counterpart. Seven outputs repeated exactly on this backend"
                isolated_table.append(f"| {key} | {roi} | {times(row['ns'])} | "
                                      f"{disposition}. `{row['log']}` |")
            else:
                reason = row["reason"].replace("|", "/").replace("\n", " ")
                isolated_table.append(f"| {key} | — | — | {reason}. `{row['log']}` |")
    if GPU_DEMOSAIC_RECORD.exists():
        isolated_table.extend(["", "Standalone full-sensor GPU demosaic proof. The available driver "
                               "includes host transfers, so it supplies picture evidence only."])
        for camera, row in json.loads(GPU_DEMOSAIC_RECORD.read_text(encoding="utf-8")).items():
            proof = (f"{row['status']}, max linear {row['max_abs']:.6g}, "
                     f"{row['over_linear']} lanes above 1e-5 across {row['pixels']} pixels"
                     if "max_abs" in row else row["reason"])
            isolated_table.append(f"- {camera} had {proof}. `{row['log']}`")
    profile_table = ["One alternating pair per setting. Values are diagnostic wall times in ms.",
                     "", "| Backend / camera / action | darktable off → on (Δ) | LUMINEXIS off → on (Δ) | Log |",
                     "| --- | ---: | ---: | --- |"]
    if PROFILE_RECORD.exists():
        profile_rows = json.loads(PROFILE_RECORD.read_text(encoding="utf-8"))
        accounting = ["", "| Backend / camera / action | Group | darktable ms (share) | LUMINEXIS ms (share) |",
                      "| --- | --- | ---: | ---: |"]
        for key, row in profile_rows.items():
            timings = []
            if row["status"] == "endpoint verified":
                for engine in ("dt", "lx"):
                    off, on = (row[f"{mode}_ns"][engine] / 1e6 for mode in ("unprofiled", "profiled"))
                    timings.append(f"{off:.3f} → {on:.3f} ({on - off:+.3f})")
            else:
                timings = ["—", "—"]
            note = row.get("reason", row["status"]).replace("\n", " ").replace("|", "/")
            profile_table.append(f"| {key} | {' | '.join(timings)} | {note}. `{row['log']}` |")
            if row["status"] == "endpoint verified":
                total = {engine: elapsed / 1e6 for engine, elapsed in row["profiled_ns"].items()}
                group = row.get("wall_group")
                if not group and key.startswith("cpu/") and key.endswith("/export-render"):
                    group = cpu_export_wall_group(
                        (HOME_DIR / row["log"]).read_text(encoding="utf-8"), row["profiled_ns"])
                assigned = {"dt": 0, "lx": 0}
                if group:
                    assigned = group["ms"]
                    members = " + ".join(group["members"])
                    dt = f"{assigned['dt']:.3f} ({assigned['dt'] / total['dt']:.1%})"
                    lx = f"{assigned['lx']:.3f} ({assigned['lx'] / total['lx']:.1%})"
                    accounting.append(f"| {key} | {members} | {dt} | {lx} |")
                dt_left, lx_left = (total[engine] - assigned[engine] for engine in ("dt", "lx"))
                accounting.append(f"| {key} | not assigned | {dt_left:.3f} ({dt_left / total['dt']:.1%}) | "
                                  f"{lx_left:.3f} ({lx_left / total['lx']:.1%}) |")
        if len(accounting) > 3:
            profile_table.extend(accounting)
    gap_text = [f"- {name} adds {ms:.3f} ms at the median ({ratio:.3f}×). Stage cause is open."
                for ms, name, ratio in sorted(gaps, reverse=True)]
    parity_text = archived_cpu_parity(rows)
    parity = [f"The Stage 1 and fresh CPU proofs have matching native float-buffer SHA-256 values "
              f"for {sum(same for _, _, same in parity_text)} of {len(parity_text)} checked "
              "actions. The failed clock period has no bearing on these output hashes. "
              "The groups include these render steps per replay."]
    parity.extend(f"- {key} had {count} {'identical' if same else 'different'} "
                  f"{'buffer' if count == 1 else 'buffers'}."
                  for key, count, same in parity_text)
    for label, content in (("A", table + (mem if len(mem) > 3 else [])),
                           ("B", profile_table if len(profile_table) > 4 else ["No profiler replays completed."]),
                           ("C", isolated_table if len(isolated_table) > 2 else ["No isolated pairs completed."]),
                           ("PARITY", parity if parity_text else ["The cross-build output checks are pending."]),
                           ("GAPS", gap_text or ["No completed row has a qualifying speed gap so far."])):
        begin, end = f"<!-- P859 {label} BEGIN -->", f"<!-- P859 {label} END -->"
        head, rest = report.split(begin, 1)
        _, tail = rest.split(end, 1)
        report = head + begin + "\n" + "\n".join(content) + "\n" + end + tail
    REPORT.write_text(report, encoding="utf-8")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("build", "build-reference", "build-profile", "build-cpu-modules", "build-proof",
                                      "build-cpu-points", "whole", "isolated", "gpu-demosaic-proof",
                                      "cpu-modules", "cpu-points", "native-sharpen",
                                      "profile", "cpu-parity", "cpu-cache-check",
                                      "report", "audit", *P863_MODES))
    cli.add_argument("--cameras", nargs="+", choices=CAMERAS, default=("xt5", "d750", "d850"))
    cli.add_argument("--backends", nargs="+", choices=("cpu", "gpu"), default=("cpu", "gpu"))
    cli.add_argument("--windows", nargs="+", choices=("1080p", "4k"), default=("1080p", "4k"))
    cli.add_argument("--cases", nargs="+", choices=CASES, default=CASES)
    cli.add_argument("--retry-blocked", action="store_true")
    cli.add_argument("--cpu-reference", action="store_true",
                     help="judge both GPU pictures against darktable's CPU picture (GPU rows only)")
    cli.add_argument("--seed-highlights", action="store_true",
                     help="retry GPU Highlights with the neutral module enabled in both Fit primes")
    args = cli.parse_args()
    if args.seed_highlights and (args.mode != "whole" or args.cases != ["highlights"]
                                 or args.backends != ["gpu"]):
        cli.error("--seed-highlights requires whole --cases highlights --backends gpu")
    configure()
    if args.mode in P863_MODES:
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "p863"))
        import task
        return task.suite(sys.modules[__name__], args)
    if args.mode.startswith("build"):
        if args.mode == "build-profile":
            legacy.DEVELOP_DT = WORK / "p859-dt-profile.exe"
        if args.mode == "build-proof":
            legacy.DEVELOP_DT = WORK / "p859-pixel-proof.exe"
        retries = [0]
        with (HOME_DIR / "build-retries.log").open("a", encoding="utf-8") as log:
            if args.mode in ("build-cpu-modules", "build-cpu-points"):
                retry_faults(lambda: build_cpu_modules(args.mode == "build-cpu-points"), log, retries)
            else:
                retry_faults(lambda: legacy.build(c_only=args.mode == "build-reference",
                                                  develop_only=args.mode in ("build-profile", "build-proof"),
                                                  parallel_compare=args.mode == "build-proof"), log, retries)
        return 0
    rows = json.loads(RECORD.read_text(encoding="utf-8")) if RECORD.exists() else {}
    if args.mode == "audit":
        audit_actions(rows)
        return 0
    if args.mode == "report":
        update_report(rows)
        return 0
    if args.mode == "isolated":
        return isolated_suite(args.cameras, args.retry_blocked)
    if args.mode == "gpu-demosaic-proof":
        return isolated_suite(args.cameras, args.retry_blocked, "gpu")
    if args.mode == "profile":
        return profile_suite(args)
    if args.mode == "cpu-parity":
        return cpu_parity(args.cameras)
    if args.mode == "cpu-cache-check":
        return cpu_cache_check()
    if args.mode in ("cpu-modules", "cpu-points"):
        return cpu_module_suite(args.retry_blocked, args.mode == "cpu-points")
    if args.mode == "native-sharpen":
        return native_sharpen_suite(args.retry_blocked)
    if args.cpu_reference and set(args.backends) != {"gpu"}:
        raise RuntimeError("--cpu-reference judges GPU rows only")
    required = (legacy.NATIVE, legacy.DEVELOP_DT, legacy.DEVELOP_LX)
    binary_hashes = {path.name: legacy.hash_file(path) for path in required}
    if any(row["binaries"] != binary_hashes for row in rows.values()):
        raise RuntimeError("benchmark binaries changed since the checkpoint")
    logs = Path(tempfile.mkdtemp(prefix="whole-", dir=HOME_DIR))
    for window in args.windows:
        for backend in args.backends:
            for camera in args.cameras:
                cases = args.cases if camera != "xt5" else sorted(args.cases, key=lambda case: case not in DETAIL)
                for case in cases:
                    if window == "4k" and case == "export-render":
                        continue
                    key = "/".join((window, backend, camera, case))
                    previous = rows.get(key)
                    if previous is not None:
                        retry = args.retry_blocked and previous["status"] == "blocked"
                        if args.seed_highlights and not previous.get("neutral_highlights_prime"):
                            previous_log = (HOME_DIR / previous["log"]).read_text(encoding="utf-8")
                            retry |= bool(cache_mismatch(previous, previous_log))
                        if not retry:
                            continue
                    log_path = logs / f"{window}-{backend}-{camera}-{case}.log"
                    faults = [0]
                    try:
                        with log_path.open("w", encoding="utf-8") as log, gate("bench"):
                            with tempfile.TemporaryDirectory(prefix="row-", dir=WORK) as directory:
                                try:
                                    result = at_normal_speed(
                                        lambda: measure(camera, backend, case, window, Path(directory), log,
                                                        faults, seed_highlights=args.seed_highlights,
                                                        by_cpu=args.cpu_reference), log)
                                except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                                    if isinstance(error, matrix.MachineBusy):
                                        raise
                                    log.write(f"Blocked: {error}\n")
                                    result = dict(status="blocked", reason=str(error))
                        row = dict(camera=camera, backend=backend, case=case,
                                   window="sensor" if case == "export-render" else window,
                                   faults=faults[0], log=log_path.relative_to(HOME_DIR).as_posix(),
                                   binaries=binary_hashes, **result)
                        if args.seed_highlights:
                            row["neutral_highlights_prime"] = True
                            if previous:
                                row["prior_log"] = previous["log"]
                                row["faults"] += previous["faults"]
                        rows[key] = row
                        save_json(RECORD, rows)
                        update_report(rows)
                        print(f"{key} {result['status']} ({faults[0]} faults)", flush=True)
                    except matrix.MachineBusy as error:
                        print(f"{key} paused: {error}", flush=True)
                        return 3
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
