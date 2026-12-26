"""Controller for paired develop proofs. Every timed execution requires a preceding proof."""
import ctypes
import json
from contextlib import contextmanager, nullcontext
import os
from array import array
from pathlib import Path
import re
import shutil
import statistics
import time
import subprocess
import tempfile

from process_memory import process_peaks

WINDOWS = {
    # The same archived physical Fit limits are used for both programs.
    "1080p": (1169, 782),
    "1440p": (1708, 1142),
    "1440p-150": (2562, 1713),
    "4k": (2785, 1862),
    "4k-150": (4178, 2793),
}
EDITS = ("exposure", "contrast", "saturation", "highlights", "mixer", "exposure-with-mixer")
CASES = ("zoom", "pan", "loupe", *EDITS, "fit", "export-render", "export-file", "memory", "memory-fit")


class MachineBusy(RuntimeError):
    pass


def wait_quiet(api, log):
    deadline = time.monotonic() + 20 * 60
    while True:
        try:
            log.write(f"pre-row CPU load {api.require_idle_cpu():.2%}\n")
            return
        except RuntimeError as exc:
            log.write(f"{exc}\n")
            log.flush()
            if "background CPU load" not in str(exc):
                raise
            if time.monotonic() >= deadline:
                raise MachineBusy("CPU remained busy for 20 minutes") from exc
            time.sleep(20)


@contextmanager
def warm_gpu_once(api, directory, log):
    """The same light RCD pulse runs for each engine. No clock settings change."""
    binary = api.WORK / "round6-harness/p845_gpu_warm-final/p845_gpu_warm.exe"
    stop = directory / "gpu-warm.stop"
    stop.unlink(missing_ok=True)
    warm_log = directory / "gpu-warm.log"
    with warm_log.open("wb") as output:
        with subprocess.Popen([binary, stop], env=api.environment(),
                              stdout=output, stderr=subprocess.STDOUT, creationflags=api.NO_WINDOW) as child:
            try:
                deadline = time.monotonic() + 30
                while "P845_WARM_READY" not in warm_log.read_text(encoding="utf-8", errors="replace"):
                    if child.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError(f"GPU warm-up did not start, exit {child.poll()}: "
                                           f"{warm_log.read_text(encoding='utf-8', errors='replace')}")
                    time.sleep(0.1)
                yield
                if child.poll() is not None:
                    raise RuntimeError(f"GPU warm-up ended during the row: {child.returncode}")
            finally:
                stop.touch()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=10)
                log.write(f"GPU warm-up exit {child.returncode}. {warm_log.read_text(encoding='utf-8', errors='replace')}\n")


@contextmanager
def warm_gpu(api, directory, log):
    """Retry a warm-up that dies at launch (random driver faults on this PC)."""
    for attempt in range(4):
        pulse = warm_gpu_once(api, directory, log)
        try:
            pulse.__enter__()
        except RuntimeError as error:
            log.write(f"warm-up launch {attempt + 1}: {error}\n")
            if attempt == 3:
                raise
            continue
        try:
            yield
        except BaseException as error:
            if not pulse.__exit__(type(error), error, error.__traceback__):
                raise
        else:
            pulse.__exit__(None, None, None)
        return


def gpu_clock():
    library = ctypes.WinDLL("nvml.dll")
    if library.nvmlInit_v2() != 0:
        raise RuntimeError("NVML initialization failed")
    try:
        device = ctypes.c_void_p()
        clock, state = ctypes.c_uint(), ctypes.c_int()
        if (library.nvmlDeviceGetHandleByIndex_v2(0, ctypes.byref(device)) != 0
                or library.nvmlDeviceGetClockInfo(device, 0, ctypes.byref(clock)) != 0
                or library.nvmlDeviceGetPerformanceState(device, ctypes.byref(state)) != 0):
            raise RuntimeError("NVML clock or power state unavailable")
        return f"{clock.value} MHz P{state.value}"
    finally:
        library.nvmlShutdown()


def records(key, stdout):
    return [line.split("\t")[1:] for line in stdout.splitlines() if line.startswith(key + "\t")]


def execute(api, command, name, log, mode, monitor=None):
    if mode == "sample" and hasattr(api, "before_sample"):
        api.before_sample()
    fixed = os.environ.get("P845_FIXED_NATIVE")
    if fixed and (Path(command[0]) == api.DEVELOP_LX or (name == "base" and Path(command[0]).name == "develop.exe")):
        fixed = Path(fixed)
        fixed.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(command[0], fixed)
        command = [fixed, *command[1:]]
    profiling = mode == "sample" and os.environ.get("P844_PROFILE") == "1"
    environment = api.environment()
    if fixed:
        environment["LX_QUIET_CRASH"] = "1"
    if profiling:
        environment.update(LX_PIPE_STAGE_MS="1", LX_PIPELINE_PROBE_GPU_TIMINGS="1", LX_PIPE_MEMORY="1")
        if os.environ.get("P859_EVENT_PROFILE") == "1":
            environment["LX_PIPELINE_PROBE_STAGE_TIMINGS"] = "1"
    measured_gpu = bool(fixed and mode == "sample" and "gpu" in command)
    if measured_gpu:
        log.write(f"{name} GPU clock before {gpu_clock()}\n")
    if monitor is None:
        result = subprocess.run(command, capture_output=True, text=True, errors="replace",
                                env=environment,
                                creationflags=api.NO_WINDOW, timeout=590)
        stdout, stderr = result.stdout, result.stderr
        peaks = None
        code = result.returncode
    else:
        with tempfile.TemporaryFile(dir=api.WORK) as file:
            process = subprocess.Popen(command, stdout=file, stderr=subprocess.STDOUT,
                                       env=environment, creationflags=api.NO_WINDOW)
            try:
                peaks = process_peaks(process, monitor)
            finally:
                if process.poll() is None:
                    process.kill()
                code = process.wait(timeout=10)
            file.seek(0)
            stdout, stderr = file.read().decode(errors="replace"), ""
    if measured_gpu:
        log.write(f"{name} GPU clock after {gpu_clock()}\n")
    log.write(f"{name} exit {code} (0x{code & 0xffffffff:08X})\n")
    for line in (stdout + "\n" + stderr).splitlines():
        if mode == "proof" and "secs (" in line:
            continue
        if not profiling and (line.startswith("P844_TIME\t") or
                              (mode == "sample" and ("secs (" in line or " ms" in line))):
            continue
        log.write(line + "\n")
    log.flush()
    if code:
        raise RuntimeError(f"{name} exited {code} (0x{code & 0xffffffff:08X})")
    return stdout, stderr, peaks


def trace_compare(api, directory, dt, lx, log):
    native_full = {int(index): tuple(map(int, size.split("x")))
                   for index, _, size in records("P844_ROUTE", lx)}
    for step, operation, rect in records("P844_TAP", dt):
        x, y, w, h, channels = map(int, rect.split(","))
        native = directory / f"lx-{step}-{operation}.f32"
        reference = directory / f"dt-{step}-{operation}.f32"
        if not native.is_file() or not reference.is_file():
            log.write(f"P844_TRACE {step} {operation} native or DT tap missing\n")
            continue
        expected = w * h * channels * 4
        full = native_full.get(int(step))
        crop = native.stat().st_size != expected and full and (
            native.stat().st_size == full[0] * full[1] * channels * 4
            and x >= 0 and y >= 0 and x + w <= full[0] and y + h <= full[1]
            and operation in ("highlights", "demosaic")
        )
        if reference.stat().st_size != expected or (native.stat().st_size != expected and not crop):
            log.write(f"P844_TRACE {step} {operation} ROI extent differs\n")
            continue
        if not crop and api.hash_file(native) == api.hash_file(reference):
            log.write(f"P844_TRACE {step} {operation} exact\n")
            continue
        maximum, outside = 0.0, 0
        with reference.open("rb") as left, native.open("rb") as right:
            for row in range(h):
                if crop:
                    right.seek(((y + row) * full[0] + x) * channels * 4)
                a, b = array("f"), array("f")
                a.frombytes(left.read(w * channels * 4))
                b.frombytes(right.read(w * channels * 4))
                for k, (va, vb) in enumerate(zip(a, b)):
                    if channels == 4 and k % 4 == 3:
                        continue
                    error = abs(va - vb)
                    maximum = max(maximum, error)
                    outside += error > 1e-5
        log.write(f"P844_TRACE {step} {operation} max_abs={maximum:.9g} over_1e-5={outside}\n")

def commands_for(api, photo, directory, case, backend, bounds, mode):
    config, cache = directory / "config", directory.parent / "opencl-cache"
    config.mkdir(exist_ok=True)
    cache.mkdir(exist_ok=True)
    return {
        "lx": [api.DEVELOP_LX, mode, photo, directory, backend, case, *map(str, bounds)],
        "dt": [api.DEVELOP_DT, photo, api.S4 / "install/share/darktable",
               api.S4 / "install/lib/darktable", config, cache, directory, backend, case, mode],
    }


def distance(api, left, right, w, h, label, log, results, detail=False):
    if not left.is_file() or not right.is_file():
        raise RuntimeError(f"{label} did not produce both frames")
    hashes = (api.hash_file(left), api.hash_file(right))
    log.write(f"{label} SHA-256 {' '.join(hashes)}\n")
    key = (hashes, w, h, detail)
    if key not in results:
        if not detail:
            try:
                output, _, _ = execute(api, [api.NATIVE, "--compare", left, right, str(w * h)],
                                       label, log, "proof")
                results[key] = (True, next(line for line in output.splitlines() if line.startswith("P844_RGB")))
                return results[key]
            except RuntimeError as error:
                if not re.search(r" exited 1 \(0x00000001\)$", str(error)):
                    raise
        def compare(executable):
            return subprocess.run(
                [executable, "--compare-perceptual", left, right, str(w * h), str(w)],
                capture_output=True, text=True, errors="replace", env=api.environment(),
                creationflags=api.NO_WINDOW, timeout=590)

        executable = getattr(api, "PERCEPTUAL_PROOF", api.DEVELOP_DT)
        result = compare(executable)
        proof = ("parallel comparison", label)
        if executable != api.DEVELOP_DT and proof not in results and result.returncode in (0, 22):
            reference = compare(api.DEVELOP_DT)
            if reference.returncode not in (0, 22):
                raise RuntimeError(f"{label} serial comparator exited {reference.returncode} "
                                   f"(0x{reference.returncode & 0xffffffff:08X})")
            if (reference.returncode, reference.stdout) != (result.returncode, result.stdout):
                raise RuntimeError(f"{label}: parallel and serial perceptual comparators differ")
            results[proof] = True
            log.write(f"{label}: parallel and serial perceptual comparators agree\n")
        log.write(f"{label}\n{result.stdout}{result.stderr}")
        if result.returncode not in (0, 22):
            raise RuntimeError(f"{label} comparator exited {result.returncode} (0x{result.returncode & 0xffffffff:08X})")
        results[key] = (result.returncode == 0, " ".join(result.stdout.splitlines()))
    return results[key]


# With a CPU reference, OpenCL may depart from darktable's own CPU picture in
# fewer than one pixel in 10,000. LUMINEXIS gets no such allowance.
OPENCL_DEPARTURE = 1e-4


def cpu_reference(api, photo, directory, case, bounds, steps, log):
    """darktable's CPU picture of every step, the arbiter between two GPU pictures."""
    command = commands_for(api, photo, directory, case, "cpu", bounds, "proof")["dt"]
    output = execute(api, command, "darktable CPU reference", log, "proof")[0]
    if len(records("P844_STEP", output)) != len(steps):
        raise RuntimeError("darktable CPU reference has another number of steps")
    for step in range(len(steps)):
        (directory / f"dt-{step}.f32").replace(directory / f"cpu-{step}.f32")
    return output


def against_cpu(api, directory, step, a, b, w, h, log, distances):
    """Errors and notes for one step judged against darktable's CPU picture."""
    cpu = directory / f"cpu-{step}.f32"
    errors = []
    lx_ok, lx = distance(api, cpu, b, w, h, f"Vulkan vs darktable CPU step {step}", log, distances, True)
    dt_ok, dt = distance(api, cpu, a, w, h, f"OpenCL vs darktable CPU step {step}", log, distances, True)
    if not lx_ok:
        errors.append(f"step {step} LUMINEXIS departs from darktable CPU: {lx}")
    if not dt_ok:
        match = re.search(r"at_or_over_0\.5=(\d+)", dt)
        if match is None or int(match[1]) >= w * h * OPENCL_DEPARTURE:
            errors.append(f"step {step} OpenCL departs too far from darktable CPU: {dt}")
    return errors, [f"Step {step} against darktable CPU. LUMINEXIS: {lx}. OpenCL: {dt}."]


def prepare_reference(api, photo, directory, case, backend, bounds, steps, log, distances):
    if case in ("zoom", "pan", "loupe"):
        commands = commands_for(api, photo, directory, case, "cpu", bounds, "reference")
        return execute(api, commands["lx"], "native CPU full-frame crop reference", log, "proof")[0]
    if case == "export-render" and backend == "gpu":
        commands = commands_for(api, photo, directory, case, "cpu", bounds, "proof")
        baseline = {}
        for engine in ("dt", "lx"):
            baseline[engine] = execute(api, commands[engine], f"{engine} CPU export reference", log, "proof")[0]
            (directory / f"{engine}-0.f32").replace(directory / f"ref-{engine}-0.f32")
        validate_pair(baseline["dt"], baseline["lx"], "cpu", len(steps), api)
        _, _, w, h, *_ = steps[0]
        ok, note = distance(api, directory / "ref-dt-0.f32", directory / "ref-lx-0.f32",
                            int(w), int(h), "CPU export agreement", log, distances)
        if not ok:
            raise RuntimeError(f"CPU export reference diverges: {note}")
        return baseline["lx"]
    return None


def validate_pair(dt, lx, backend, expected, api):
    decoded = records("P844_RAW", dt)
    if len(decoded) != 1 or decoded != records("P844_RAW", lx):
        raise RuntimeError("decoded mosaic dimensions or SHA-256 differ")
    dt_steps, lx_steps = records("P844_STEP", dt), records("P844_STEP", lx)
    if len(dt_steps) != expected or len(lx_steps) != expected:
        raise RuntimeError(f"step counts differ: DT {len(dt_steps)}, LX {len(lx_steps)}, expected {expected}")
    for index, (reference, native) in enumerate(zip(dt_steps, lx_steps)):
        if reference != native:
            raise RuntimeError(f"step {index} ROI, device, threads or effective module/parameter record differs")
    boundary = records("P844_BOUNDARY", dt)
    if len(boundary) != expected or boundary != records("P844_BOUNDARY", lx):
        raise RuntimeError("render endpoints differ")
    if backend == "gpu":
        devices = [records("P844_ADAPTER", out) for out in (dt, lx)]
        if any(len(device) != 1 for device in devices):
            raise RuntimeError("physical GPU identity is missing")
        if api.adapter_id(devices[0][0][0]) != api.adapter_id(devices[1][0][0]):
            raise RuntimeError("physical GPU identity differs")
    contexts = records("P844_CONTEXT", dt)
    if contexts != records("P844_CONTEXT", lx):
        full = {record[0] for record in records("P844_ROUTE", lx) if record[1] == "full-frame-crop"}
        if [record for record in contexts if record[0] not in full] != records("P844_CONTEXT", lx):
            raise RuntimeError("detail context rectangles differ")


def paired(api, photo, directory, case, backend, bounds, mode, order, log, steps, reference, distances,
           memory=False, base_binary=None, saved=None, strict=False, diagnostic_mismatch=False, edit_step=None,
           by_cpu=False):
    commands = commands_for(api, photo, directory, case, backend, bounds, mode)
    if base_binary is not None:
        commands["base"] = [base_binary, *commands["lx"][1:]]
    outcomes = {}
    errors = []
    saved = saved or {}
    for engine in order:
        try:
            if engine in saved:
                outcomes[engine] = saved[engine]
                for step in range(len(steps)):
                    shutil.copyfile(directory / f"anchor-{engine}-{step}.f32",
                                    directory / f"{engine}-{step}.f32")
                continue
            outcome = execute(api, commands[engine], engine, log, mode,
                              (backend == "gpu") if memory else None)
            outcomes[engine] = outcome
            if base_binary is not None and engine in ("base", "lx"):
                prefix = "base" if engine == "base" else "r6"
                for step in range(len(steps)):
                    (directory / f"lx-{step}.f32").replace(directory / f"{prefix}-{step}.f32")
            if engine in ("dt", "base") and mode == "proof" and base_binary is not None:
                for step in range(len(steps)):
                    shutil.copyfile(directory / f"{engine}-{step}.f32",
                                    directory / f"anchor-{engine}-{step}.f32")
        except MachineBusy:
            raise
        except (OSError, RuntimeError, subprocess.SubprocessError) as exc:
            errors.append(str(exc))
    if errors:
        raise RuntimeError(", ".join(errors))
    dt, lx = (outcomes[engine][0] for engine in ("dt", "lx"))
    validate_pair(dt, lx, backend, len(steps), api)
    if strict and backend == "gpu" and not records("P844_ADAPTER", lx)[0][0].endswith(" Vulkan"):
        raise RuntimeError("the requested native Vulkan device is not active")
    if base_binary is not None:
        validate_pair(dt, outcomes["base"][0], backend, len(steps), api)
    if reference is not None and records("P844_RAW", lx) != records("P844_RAW", reference):
        raise RuntimeError("CPU reference decoded a different mosaic")
    notes = []
    for step, (x, y, w, h, *_rest) in enumerate(steps):
        w, h = int(w), int(h)
        suffix = "tif" if case == "export-file" else "f32"
        a = directory / f"dt-{step}.{suffix}"
        b = directory / f"{'r6' if base_binary is not None else 'lx'}-{step}.{suffix}"
        base = directory / f"base-{step}.{suffix}"
        try:
            if base_binary is not None:
                ok, extent = distance(api, b, base, w, h, f"round 6 vs base step {step}", log, distances)
                if not ok:
                    errors.append(f"step {step} round 6 and base differ: {extent}")
                if int(x) or int(y):
                    ok, extent = distance(api, directory / f"ref-lx-{step}.f32", base, w, h,
                                          f"base vs CPU full crop step {step}", log, distances, True)
                    if not ok:
                        errors.append(f"step {step} base departs from CPU full crop: {extent}")
            if by_cpu:
                found, note = against_cpu(api, directory, step, a, b, w, h, log, distances)
                errors += found
                notes += note
                continue
            if case == "export-file":
                execute(api, [api.DEVELOP_LX, "compare-tiff", a, b, str(w), str(h)], f"TIFF step {step}", log, "proof")
                continue
            if case == "export-render" and backend == "gpu":
                cpu = directory / "ref-dt-0.f32"
                lx_ok, lx_extent = distance(api, cpu, b, w, h, "Vulkan vs darktable CPU", log, distances, True)
                _, dt_extent = distance(api, cpu, a, w, h, "OpenCL vs darktable CPU", log, distances, True)
                cross_ok, cross_extent = distance(api, a, b, w, h, "OpenCL vs Vulkan", log, distances, True)
                notes.append(f"Vulkan vs CPU: {lx_extent}. OpenCL vs CPU: {dt_extent}. OpenCL vs Vulkan: {cross_extent}.")
                if not lx_ok:
                    errors.append("native GPU export departs from the matching CPU reference")
                if not cross_ok and strict:
                    errors.append("OpenCL and Vulkan export pictures differ")
                elif not cross_ok:
                    notes.append("OpenCL output caveat authorized for export.")
            else:
                if int(x) or int(y):
                    ref = directory / f"ref-lx-{step}.f32"
                    for label, output in (("darktable", a), ("LUMINEXIS", b)):
                        match, extent = distance(api, ref, output, w, h, f"{label} vs CPU full crop step {step}",
                                                 log, distances, True)
                        if not match:
                            errors.append(f"step {step} {label} departs from CPU full crop: {extent}")
                ok, extent = distance(api, a, b, w, h, f"paired step {step}", log, distances)
                if strict:
                    notes.append(f"Step {step}: {extent}")
                if not ok:
                    errors.append(f"step {step} paired picture differs: {extent}")
        finally:
            a.unlink(missing_ok=True)
            b.unlink(missing_ok=True)
            base.unlink(missing_ok=True)
    if os.environ.get("P844_STAGE_TRACE") and mode == "proof":
        trace_compare(api, directory, dt, lx, log)
    if errors and not diagnostic_mismatch:
        raise RuntimeError("\n".join(errors))
    notes.extend(errors)
    totals, peaks = {}, {}
    if mode == "sample":
        for engine, (stdout, _, peak) in outcomes.items():
            if engine in saved:
                continue
            clocks = records("P844_TIME", stdout)
            if len(clocks) != len(steps) or any(int(value) <= 0 for _, value in clocks):
                raise RuntimeError(f"{engine} missing positive render clock")
            values = [int(value) for _, value in clocks]
            totals[engine] = (values[edit_step] if edit_step is not None
                              else statistics.median(values[1:]) if case in EDITS else values[-1])
            log.write(f"{engine} measured steps ns {values} selected {totals[engine]}\n")
            if memory:
                peaks[engine] = peak
    if records("P844_ROUTE", lx):
        notes.append("Native full-frame fallback and crop included.")
    if base_binary is not None and records("P844_ROUTE", outcomes["base"][0]):
        notes.append("Base full-frame fallback and crop included.")
    return totals, peaks, notes, outcomes


def nt_fault(error):
    return any(f"exited {code}" in str(error) for code in (0xC0000005, 0xC000001D))


def stats(values):
    return [min(values), statistics.median(values), max(values)]


def camera_row(api, camera, case, backend, window, folder, sample, log, deadline, diagnostic=False,
               base_binary=None, historical=None):
    source = api.PHOTOS[camera]
    original = api.hash_file(source)
    photo = folder / source.name
    log.write(f"RAW SHA-256 before {original}\n")
    try:
        shutil.copyfile(source, photo)
        if api.hash_file(photo) != original:
            raise RuntimeError("RAW snapshot hash differs")
        bounds = WINDOWS[window]
        metric = {"memory": "export-render", "memory-fit": "fit"}.get(case, case)
        execute(api, [api.DEVELOP_LX, "plan", photo, folder, backend, metric, *map(str, bounds)],
                "plan", log, "proof")
        steps = [line.split() for line in (folder / "steps.txt").read_text().splitlines()]
        distances = {}
        reference = prepare_reference(api, photo, folder, metric, backend, bounds, steps, log, distances)
        args = (api, photo, folder, metric, backend, bounds)
        extra = (log, steps, reference, distances)
        order_forward = ("dt", "base", "lx") if base_binary is not None else ("dt", "lx")
        order_reverse = order_forward[::-1]
        bound = {"base_binary": base_binary}
        try:
            _, _, notes, proof_outcomes = paired(*args, "proof", order_forward, *extra, **bound)
        except RuntimeError as initial:
            log.write(f"repeating failed proof: {initial}\n")
            try:
                _, _, notes, proof_outcomes = paired(*args, "proof", order_reverse, *extra, **bound)
            except RuntimeError as repeat:
                raise RuntimeError(f"reproduced proof failure: {repeat}") from initial
            if not nt_fault(initial):
                raise RuntimeError(f"unstable proof: first attempt failed, repeat passed: {initial}") from initial
            notes.append(f"Initial proof process exited with an NT fault ({initial}). The replay passed.")
        if not sample:
            return {"status": "proof passed", "notes": notes}
        if diagnostic:
            totals, _, _, _ = paired(*args, "sample", order_reverse, *extra, **bound)
            return {"status": "diagnostic only", "total_ns": totals}
        monitor = metric in ("fit", "export-render")
        repeats = []
        checked = {}
        check_ns = {engine: [] for engine in (historical or {})}
        for attempt in range(2):
            series = {engine: [] for engine in order_forward}
            memory = {engine: [] for engine in series}
            for index in range(7):
                if time.monotonic() >= deadline:
                    raise RuntimeError("machine budget expired before the seven-pair series completed")
                order = order_reverse if (attempt + index) % 2 else order_forward
                saved = {engine: proof_outcomes[engine] for engine, keep in checked.items() if keep}
                try:
                    totals, peaks, observed, _ = paired(*args, "sample", order, *extra, memory=monitor,
                                                        saved=saved, **bound)
                except RuntimeError as error:
                    if not nt_fault(error):
                        raise
                    log.write(f"sample pair {index + 1} access violation, retrying once: {error}\n")
                    totals, peaks, observed, _ = paired(*args, "sample", order, *extra, memory=monitor,
                                                        saved=saved, **bound)
                    observed.append("One access-violation pair restarted and re-proved.")
                for engine, total in totals.items():
                    series[engine].append(total)
                    if monitor:
                        memory[engine].append(peaks[engine])
                if attempt == 0:
                    for engine, checks in check_ns.items():
                        if len(checks) == 3:
                            continue
                        checks.append(totals[engine])
                        if len(checks) == 3:
                            old = historical[engine]["ns_min_median_max"][engine][1]
                            checked[engine] = abs(statistics.median(checks) - old) <= 0.05 * old
                            log.write(f"{engine} check ns {checks}, prior median {old}, reused {checked[engine]}\n")
                notes.extend(note for note in observed if note not in notes)
            summary = {engine: stats(values) for engine, values in series.items() if values}
            for engine, keep in checked.items():
                if keep:
                    summary[engine] = historical[engine]["ns_min_median_max"][engine]
                    note = f"Saved {engine} timing series passed three checks within 5%."
                    if note not in notes:
                        notes.append(note)
            repeats.append(summary)
            noisy = any(hi - lo > 0.15 * median for lo, median, hi in summary.values())
            if not noisy or attempt == 1:
                row = {"status": "noisy" if noisy else "measurement verified",
                       "ns_min_median_max": summary, "notes": notes,
                       "attempts_ns": repeats}
                if monitor:
                    row["memory_bytes"] = {engine: {
                        key: stats([peak[key] for peak in peaks]) for key in peaks[0]
                    } for engine, peaks in memory.items() if peaks}
                    for engine, keep in checked.items():
                        if keep:
                            row["memory_bytes"][engine] = historical[engine]["memory_bytes"][engine]
                return row
    finally:
        final = api.hash_file(source)
        log.write(f"RAW SHA-256 after {final}\n")
        if final != original or (photo.exists() and api.hash_file(photo) != original):
            raise RuntimeError("RAW SHA-256 changed")


def final_row(api, row):
    p = api.ROOT / "docs/tasks/P8-44-result.md"
    final = "## Final comparison"
    final_build = row.get("round") == "Final"
    round6 = final_build or row.get("round") == 6
    marker = "<!-- P844 Round 6 rows end -->" if round6 else "<!-- P844 Stage 3 rows end -->"
    text = p.read_text(encoding="utf-8-sig")
    if final_build:
        marker = "<!-- P844 Final rows end -->"
        if marker not in text:
            text = text.replace("## Final comparison", "## Round 6 checkpoint", 1)
    if marker not in text:
        head, rest = text.split("\n", 1)
        table = ("| Camera | Case | Window | Engine | darktable ms | Base ms | Round 6 ms | R6 / DT | R6 / base | Verdict | Note |"
                 if round6 else
                 "| Camera | Case | Window | Engine | darktable ms | LUMINEXIS ms | LX / DT | Verdict | Note |")
        if final_build:
            table = table.replace("Round 6", "Final").replace("R6 /", "Final /")
        cols = table.count("|") - 1
        text = (head + "\n\n" + final + "\n\n" + table + "\n| " +
                " | ".join(["---"] * cols) + " |\n" + marker + "\n" + rest)
    start, remainder = text.split(final + "\n", 1)
    table, after = remainder.split(marker, 1)
    value = row.get("ns_min_median_max")
    key = f"| {row['camera'].upper()} | {row['case']} | {row['window']} | {row['backend'].upper()} |"
    note = " ".join(row.get("notes", []))
    if value:
        dt, lx = value["dt"], value["lx"]
        ratio = lx[1] / dt[1]
        verdict = "faster" if ratio < 1 else "slower" if ratio > 1 else "tie"
        if row["status"] == "noisy":
            verdict = "noisy"
            note += " Min-max spread " + ", ".join(
                f"{engine} {(hi-lo)/med:.0%}" for engine, (lo, med, hi) in value.items()) + "."
        note += " No paired module split (100% unattributed)."
        memory = row.get("memory_bytes")
        if memory:
            for counter in memory["dt"]:
                readings = ", ".join(f"{engine} {'/'.join(f'{v/1048576:.1f}' for v in peak[counter])}"
                                     for engine, peak in memory.items())
                note += f" {counter} MiB {readings}."
        order = ("dt", "base", "lx") if round6 else ("dt", "lx")
        cells = [" / ".join(f"{number / 1e6:.3f}" for number in value[engine]) for engine in order]
        cells.append(f"{ratio:.3f}")
        if round6:
            cells.append(f"{lx[1] / value['base'][1]:.3f}")
        cells += [verdict, note.strip()]
    else:
        cells = ["?"] * (5 if round6 else 3) + [row["status"], row.get("reason", note)]
    line = key + " " + " | ".join(cell.replace("|", "/").replace("\n", " ") for cell in cells) + " |"
    table = "\n".join(item for item in table.split("\n") if not item.startswith(key))
    temp = p.with_suffix(".tmp")
    temp.write_text(start + final + "\n" + table + line + "\n" + marker + after, encoding="utf-8")
    os.replace(temp, p)


def round5_reference(api):
    report = (api.ROOT / "docs/tasks/P8-44-result.md").read_text(encoding="utf-8")
    marker = "- develop-sample "
    old = {}
    for line in report.splitlines():
        if not line.startswith(marker) or "develop-sample-uoshhxcy" not in line:
            continue
        begin, end = line.find("{"), line.rfind("}. Log file")
        if begin < 0 or end < 0:
            continue
        row = json.loads(line[begin:end + 1])
        if row.get("backend") == "cpu" and row.get("window") in ("1080p", "sensor") and row.get("ns_min_median_max"):
            old[row["camera"], row["case"]] = row
    return old


def final_checkpoint(api, row):
    path = api.ROOT / "docs/tasks/P8-45-verify.md"
    marker = "<!-- P845 final timings -->"
    doc = path.read_text(encoding="utf-8-sig")
    if marker not in doc:
        doc += "\n### Matched matrix checkpoint\n\n" + marker + "\n"
    key = " ".join(str(row[field]) for field in ("camera", "backend", "case", "window"))
    timings = row.get("ns_min_median_max")
    evidence = ("Min/median/max ns " + json.dumps(timings)) if timings else row["reason"]
    line = f"- {key}. {row['status']}. {evidence}. Log {row['log']}.\n\n"
    temp = path.with_suffix(".matrix.tmp")
    temp.write_text(doc.replace(marker, line+marker, 1), encoding="utf-8")
    os.replace(temp, path)


def recorded_rows(api, mode):
    report = (api.ROOT / "docs/tasks/P8-44-result.md").read_text(encoding="utf-8")
    latest = {}
    for line in report.splitlines():
        if not line.startswith(f"- {mode} "):
            continue
        begin, end = line.find("{"), line.rfind("}. Log file")
        if begin < 0 or end < 0:
            continue
        row = json.loads(line[begin:end + 1])
        key = tuple(row[field] for field in ("camera", "backend", "case", "window"))
        latest[key] = row
    return latest

def round6_completed(api):
    return {key for key, row in recorded_rows(api, "develop-round6").items()
            if row.get("ns_min_median_max")}


def suite(api, args, cameras):
    selected = args.cases.split(",") if args.cases else CASES
    backends = args.backends.split(",")
    windows = args.windows.split(",")
    if set(selected) - set(CASES) or set(backends) - {"cpu", "gpu"} or set(windows) - WINDOWS.keys():
        raise SystemExit("unknown case, backend or window")
    diagnostic = args.mode == "develop-profile"
    final_build = args.mode == "develop-final"
    round6 = args.mode == "develop-round6" or final_build
    base_binary = api.WORK.parent / "base-r5/target/round6-harness/develop-base/develop.exe" if round6 else None
    if base_binary is not None and not base_binary.is_file():
        raise SystemExit("the base benchmark binary must be built in its own target")
    prior = round5_reference(api) if round6 else {}
    completed = round6_completed(api) if args.resume_round6 else set()
    saved_rows = recorded_rows(api, "develop-round6") if final_build else {}
    if final_build:
        verification = api.ROOT / "docs/tasks/P8-45-verify.md"
        if "### A verdict" not in verification.read_text(encoding="utf-8-sig"):
            raise SystemExit("Write the correctness verdict before performance work.")
        os.environ["P845_FIXED_NATIVE"] = str(api.WORK / "final/pinned/p844_develop.exe")
        if args.resume_final:
            completed = {key for key, row in recorded_rows(api, args.mode).items()
                         if row.get("ns_min_median_max")}

    sample = args.mode in ("develop-sample", "develop-profile", "develop-round6", "develop-final")
    if diagnostic:
        os.environ["P844_PROFILE"] = "1"
    else:
        os.environ.pop("P844_PROFILE", None)
    logs = Path(tempfile.mkdtemp(prefix=f"{args.mode}-", dir=api.WORK))
    deadline = time.monotonic() + args.minutes * 60
    failed = False
    for window in windows:
        for camera in cameras:
            if args.skip_4k_xt5 and window == "4k" and camera == "xt5":
                continue
            for backend in backends:
                cases = [case for case in selected if window == windows[0]
                         or case in (*EDITS, "fit", "zoom", "pan", "loupe", "memory-fit")]
                cases = [case for case in cases if (camera, backend, case,
                         "sensor" if case in ("export-render", "export-file", "memory") else window)
                         not in completed]
                if not cases or time.monotonic() >= deadline:
                    continue
                with api.gate("bench"), tempfile.TemporaryDirectory(prefix="group-", dir=api.WORK) as group:
                    for case in cases:
                        if time.monotonic() >= deadline:
                            break
                        output_window = "sensor" if case in ("export-render", "export-file", "memory") else window
                        log_path = logs / f"{case}-{camera}-{backend}-{window}.log"
                        with log_path.open("w", encoding="utf-8") as log:
                            try:
                                with tempfile.TemporaryDirectory(prefix="row-", dir=group) as tmp:
                                    if final_build:
                                        wait_quiet(api, log)
                                    elif sample:
                                        log.write(f"pre-row CPU load {api.require_idle_cpu():.2%}\n")
                                    historic = {}
                                    if window == "1080p" and backend == "cpu" and (camera, case) in prior:
                                        historic["dt"] = prior[camera, case]
                                    saved_row = saved_rows.get((camera, backend, case, output_window), {})
                                    if series := saved_row.get("ns_min_median_max"):
                                        historic.update({engine: saved_row for engine in ("dt", "base") if engine in series})
                                    power = warm_gpu(api, Path(tmp), log) if final_build and backend == "gpu" else nullcontext()
                                    with power:
                                        result = camera_row(api, camera, case, backend, window, Path(tmp), sample,
                                                            log, deadline, diagnostic, base_binary, historic)
                                    if final_build and result.get("ns_min_median_max"):
                                        log.write(f"post-row CPU load {api.require_idle_cpu():.2%}\n")
                            except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as exc:
                                result = {"status": "blocked", "reason": str(exc)}
                                log.write(f"blocked: {exc}\n")
                        failed |= result["status"] == "blocked"
                        row = dict(camera=camera, backend=backend, case=case, window=output_window,
                                   log=str(log_path), **result)
                        if round6:
                            row["round"] = "Final" if final_build else 6
                        api.journal(args.mode, row)
                        if args.mode in ("develop-sample", "develop-round6", "develop-final"):
                            final_row(api, row)
                        if final_build:
                            final_checkpoint(api, row)
                        print(json.dumps(row), flush=True)
                        if result.get("reason") == "CPU remained busy for 20 minutes":
                            return 3
    return int(failed)
