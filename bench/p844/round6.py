"""Gated P8-44 Round 6 correctness on Windows."""
from collections import Counter
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import run as api

BASE = api.WORK.parent / "base-r5"
BASE_TARGET = BASE / "target"
LOGS = api.WORK / "round6"
DEBUGGER = LOGS / "p844-crash-probe.exe"
REPORT = api.ROOT / "docs/tasks/P8-32-result-r6.md"
ORACLES = {
    "P534_ORACLE_DIR": r"D:\Dev-temp\luminexis\P5-34\target\oracle",
    "LX_ROTATEPIXELS_CAPTURES": r"D:\Dev-temp\luminexis\P8-32\p704",
}
CARGO = ["cargo", "test", "--offline", "--locked", "--release"]
PORTS = ("lx-par", "lx-op-colorin", "lx-op-channelmixerrgb", "lx-op-sigmoid",
         "lx-op-sharpen", "lx-op-finalscale", "lx-op-demosaic-rcd", "lx-op-demosaic-xtrans")


def append(line):
    text = REPORT.read_text(encoding="utf-8")
    marker = "<!-- P844 R6 steps -->"
    temporary = REPORT.with_suffix(".tmp")
    temporary.write_text(text.replace(marker, line + "\n\n" + marker, 1), encoding="utf-8")
    os.replace(temporary, REPORT)


def launch(command, cwd, output, env, timeout=590, idle_timeout=False):
    with output.open("wb") as log:
        log.write((subprocess.list2cmdline([str(arg) for arg in command]) + "\n").encode())
        log.flush()
        with subprocess.Popen(command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT,
                              creationflags=api.NO_WINDOW) as process:
            deadline = time.monotonic() + timeout
            size = output.stat().st_size
            while True:
                try:
                    return process.wait(timeout=min(10, max(0.1, deadline - time.monotonic())))
                except subprocess.TimeoutExpired:
                    current_size = output.stat().st_size
                    if idle_timeout and current_size != size:
                        size = current_size
                        deadline = time.monotonic() + timeout
                    if time.monotonic() < deadline:
                        continue
                    # Kill the known job tree, including any cargo shim child
                    # and test runner, before releasing the machine gate.
                    if process.poll() is None:
                        subprocess.run(["taskkill.exe", "/pid", str(process.pid), "/t", "/f"],
                                       stdout=log, stderr=subprocess.STDOUT, creationflags=api.NO_WINDOW,
                                       timeout=20, check=False)
                        if process.poll() is None:
                            process.kill()
                        process.wait(timeout=10)
                    log.write(f"\nKilled after {timeout} seconds {'without output' if idle_timeout else 'elapsed'}.\n".encode())
                    return "timeout"


def displayed(code):
    return f"{code} (0x{code & 0xffffffff:08X})" if isinstance(code, int) else str(code)


def check_build(label, command, root, env, output):
    start = time.monotonic()
    with api.gate("heavy"):
        code = launch(command, root, output, env)
    append(f"- {label}. Exit {displayed(code)}. Elapsed {time.monotonic()-start:.2f} s. Log {output}.")
    print(label, displayed(code), flush=True)
    if code and "access is denied" in output.read_text(encoding="utf-8", errors="replace").casefold():
        raise RuntimeError(f"Build path denied. See exact tool and path in {output}")
    return code


def debugger():
    with tempfile.TemporaryDirectory(prefix="gcc-", dir=api.WORK) as scratch:
        code = check_build("Compile Windows stack-capture launcher",
                           [api.UCRT / "gcc.exe", "-municode", "-O2", "-Wall", "-Wextra",
                            api.HERE / "win_crash_probe.c", "-o", DEBUGGER, "-ldbghelp"],
                           api.ROOT, api.environment() | dict(TMP=scratch, TEMP=scratch, TMPDIR=scratch),
                           LOGS / "debugger-build.log")
    if code:
        return False
    args = subprocess.list2cmdline([str(DEBUGGER), "--exercise"])
    log = LOGS / "debugger-self-check.log"
    with api.gate("bench"):
        code = launch([DEBUGGER, args], api.ROOT, log, api.environment(), 30)
    output = log.read_text(encoding="utf-8", errors="replace")
    works = code == 0xC0000005 and "P844_FAULT" in output and "P844_STACK 0" in output
    append(f"- Stack-capture self-check. Intentional exception exit {displayed(code)}. "
           f"Fault record and stack {'present' if works else 'unavailable'}. Log {log}.")
    return works


def replay(binary, label, case, debug):
    source = api.PHOTOS["d850"]
    report = LOGS / f"crash-{label}-{case}.log"
    codes = Counter()
    faults = []
    with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-crash-", dir=api.WORK) as path:
        folder = Path(path)
        photo = folder / source.name
        before = api.hash_file(source)
        shutil.copyfile(source, photo)
        if api.hash_file(photo) != before:
            raise RuntimeError("RAW copy hash differs")
        hashes = set()
        with report.open("w", encoding="utf-8") as log:
            log.write(f"Original SHA-256 before {before}\n")
            log.flush()
            try:
                tail = [str(photo), str(folder), "gpu", case, "1169", "782"]
                environment = api.environment() | ORACLES | {"LX_QUIET_CRASH": "1"}
                plan = [str(binary), "plan", *tail]
                plan_log = folder / "plan.log"
                code = launch(plan, api.ROOT, plan_log, environment)
                log.write(plan_log.read_text(encoding="utf-8", errors="replace"))
                if code:
                    raise RuntimeError(f"plan exited {displayed(code)}")
                child = [str(binary), "sample", *tail]
                # Keep at least 20 runs in the original launcher conditions.
                # A second-chance debugger's probe does not replace those runs.
                for index in range(1, 23 if debug else 21):
                    use_debugger = debug and index > 20
                    cmd = [DEBUGGER, subprocess.list2cmdline(child)] if use_debugger else child
                    rawlog = folder / "process.log"
                    start = time.monotonic()
                    code = launch(cmd, api.ROOT, rawlog, environment)
                    stdout = rawlog.read_text(encoding="utf-8", errors="replace")
                    codes[displayed(code)] += 1
                    phase = "before adapter selection"
                    for marker, label_text in (("P844_ADAPTER", "device selected, shader preparation incomplete"),
                                               ("P844_GPU_SETUP", "shader preparation complete"),
                                               ("P844_BEGIN", "render or readback"),
                                               ("P844_TIME", "last completed clock before exit")):
                        if marker in stdout:
                            phase = label_text
                    log.write(f"Run {index}, debugger={use_debugger}, exit {displayed(code)}, "
                              f"elapsed {time.monotonic()-start:.2f} s, phase {phase}\n{stdout}")
                    image = folder / ("lx-0.f32" if case == "fit" else "lx-3.f32")
                    if code == 0 and image.is_file():
                        digest = api.hash_file(image)
                        hashes.add(digest)
                        log.write(f"Final RGB buffer SHA-256 {digest}\n")
                    for image in folder.glob("lx-*.f32"):
                        image.unlink()
                    if code:
                        faults.append(f"run {index} {displayed(code)} at {phase}")
                    log.flush()
                    os.fsync(log.fileno())
                    if code == 0xC0000005 and not use_debugger and debug:
                        trace = folder / "trace.log"
                        trace_exit = launch([DEBUGGER, subprocess.list2cmdline(child)], api.ROOT, trace, environment)
                        log.write(f"Immediate debugger replay exit {displayed(trace_exit)}\n")
                        log.write(trace.read_text(encoding="utf-8", errors="replace"))
                        for image in folder.glob("lx-*.f32"):
                            image.unlink()
                        log.flush()
            finally:
                after = api.hash_file(source)
                snapshot = api.hash_file(photo)
                log.write(f"Original SHA-256 after {after}; copy SHA-256 after {snapshot}\n")
                if before != after or before != snapshot:
                    raise RuntimeError("RAW SHA-256 changed")
    detail = ", ".join(faults) if faults else "no process fault"
    append(f"- D850 GPU {case}, {label}. Exit counts {dict(codes)}. {len(hashes)} distinct final RGB hashes. "
           f"{detail}. RAW hashes matched. Log {report}.")
    print(label, case, dict(codes), detail, flush=True)


def crash_cases():
    retry = check_build("Round 6 driver build retry after the rustc access violation",
                        ["cargo", "build", "--offline", "--locked", "--release", "-p", "lx-pipe",
                         "--example", "p844_develop"],
                        api.ROOT / "luminexis", api.environment() | ORACLES, LOGS / "driver-retry.log")
    trace = debugger()
    for binary, label in ((BASE_TARGET / "release/examples/p844_develop.exe", "base"),
                          (api.DEVELOP_LX, "round6")):
        if not binary.is_file() or (label == "round6" and retry):
            append(f"- {label} crash replay blocked by an unavailable fresh driver. "
                   "No older executable was substituted.")
            continue
        for case in ("fit", "contrast"):
            try:
                replay(binary, label, case, trace)
            except (OSError, RuntimeError, subprocess.SubprocessError) as error:
                append(f"- D850 GPU {label} {case} blocked. {error}.")
                print(label, case, error, flush=True)


def suites():
    configs = [
        ("lx-pipe", api.ROOT / "luminexis", ["-p", "lx-pipe"], {}),
        ("lx-app native", api.ROOT / "luminexis", ["-p", "lx-app"], {"LX_TEST_RENDER_ENGINE": "native"}),
        ("lx-app native-vulkan", api.ROOT / "luminexis", ["-p", "lx-app"],
         {"LX_TEST_RENDER_ENGINE": "native-vulkan"}),
        ("lx-library", api.ROOT / "luminexis", ["-p", "lx-library"], {}),
        ("lx-semantic", api.ROOT / "luminexis", ["-p", "lx-semantic"], {}),
    ]
    configs += [(port, api.ROOT / "ports" / port, [], {}) for port in PORTS]
    for label, root, extra, variant in configs:
        log = LOGS / (label.replace(" ", "-") + ".log")
        with api.gate("heavy"), tempfile.TemporaryDirectory(prefix="r6-suite-", dir=api.WORK) as scratch:
            env = api.environment() | ORACLES | variant | {
                "TMP": scratch, "TEMP": scratch, "TMPDIR": scratch,
                "LX_DATA": str(Path(scratch) / "data"), "LX_LIBRARY_STORE": str(Path(scratch) / "library"),
            }
            before = {key: api.hash_file(api.PHOTOS[key]) for key in ("d750", "d850", "xt5")}
            start = time.monotonic()
            try:
                code = launch([*CARGO, *extra], root, log, env, idle_timeout=True)
            finally:
                after = {key: api.hash_file(api.PHOTOS[key]) for key in before}
                if before != after:
                    raise RuntimeError(f"{label} changed the corpus SHA-256")
        content = log.read_text(encoding="utf-8", errors="replace")
        summaries = [line for line in content.splitlines() if line.startswith("test result:")]
        failed = [line for line in content.splitlines() if line.endswith(" ... FAILED")]
        append(f"- Suite {label}. Exit {displayed(code)}. Elapsed {time.monotonic()-start:.2f} s. "
               f"RAW hashes matched. {' '.join(summaries)} {' '.join(failed)} Log {log}.")
        print(label, displayed(code), flush=True)
        if code and "access is denied" in content.casefold() and not summaries:
            raise RuntimeError(f"Build path denied. See exact tool and path in {log}")


def targeted_suites():
    workspace = api.ROOT / "luminexis"
    jobs = []
    for label, package, variant in (
        ("lx-pipe", "lx-pipe", {}),
        ("lx-semantic", "lx-semantic", {}),
        ("lx-app-native", "lx-app", {"LX_TEST_RENDER_ENGINE": "native"}),
        ("lx-app-native-vulkan", "lx-app", {"LX_TEST_RENDER_ENGINE": "native-vulkan"}),
    ):
        path = LOGS / f"{label}.log"
        if path.is_file() and "STATUS_ACCESS_VIOLATION" in path.read_text(encoding="utf-8", errors="replace"):
            jobs.append((f"{label} retry", workspace, [*CARGO, "-p", package], variant))
    jobs.append(("offscreen device loss", workspace,
                 [*CARGO, "-p", "lx-app", "--test", "device_loss_paint", "--", "--nocapture"],
                 {"LX_TEST_RENDER_ENGINE": "native-vulkan"}))
    # lx-par is a standalone port without a tracked lockfile. Stage the
    # source bytes so Cargo's generated lockfile never touches the worktree.
    port = LOGS / "lx-par-source"
    if not port.exists():
        shutil.copytree(api.ROOT / "ports/lx-par", port, ignore=shutil.ignore_patterns("target", "Cargo.lock"))
    jobs.append(("lx-par staged", port, ["cargo", "test", "--offline", "--release"], {}))
    for revision, tree, target in (("round6", api.ROOT, api.WORK), ("base", BASE, BASE_TARGET)):
        jobs.append((f"channel mixer gate2 {revision}", tree / "ports/lx-op-channelmixerrgb",
                     [*CARGO, "--test", "gate2"], {"CARGO_TARGET_DIR": str(target)}))
    for label, root, command, settings in jobs:
        name = label.replace(" ", "-")
        log = LOGS / f"{name}.log"
        with api.gate("heavy"), tempfile.TemporaryDirectory(prefix="r6-suite-", dir=api.WORK) as scratch:
            environment = api.environment() | ORACLES | settings | {
                "TMP": scratch, "TEMP": scratch, "TMPDIR": scratch, "LX_QUIET_CRASH": "1",
                "LX_DATA": str(Path(scratch) / "data"), "LX_LIBRARY_STORE": str(Path(scratch) / "library"),
            }
            start = time.monotonic()
            before = {key: api.hash_file(api.PHOTOS[key]) for key in ("d750", "d850", "xt5")}
            code = launch(command, root, log, environment, idle_timeout=True)
            after = {key: api.hash_file(api.PHOTOS[key]) for key in before}
            if before != after:
                raise RuntimeError(f"{label} changed corpus SHA-256")
        content = log.read_text(encoding="utf-8", errors="replace")
        details = " ".join(line for line in content.splitlines()
                           if line.startswith("test result:") or line.endswith(" ... FAILED"))
        append(f"- Suite {label}. Exit {displayed(code)}. Elapsed {time.monotonic()-start:.2f} s. "
               f"RAW hashes matched. {details} Log {log}.")
        print(label, displayed(code), flush=True)
        if code and "access is denied" in content.casefold() and "test result:" not in content:
            raise RuntimeError(f"Build path denied. See exact tool and path in {log}")


def cached_native_suite():
    log = LOGS / "lx-app-native-after-build.log"
    start = time.monotonic()
    with api.gate("heavy"), tempfile.TemporaryDirectory(prefix="r6-suite-", dir=api.WORK) as scratch:
        environment = api.environment() | ORACLES | {
            "LX_TEST_RENDER_ENGINE": "native", "LX_QUIET_CRASH": "1",
            "TMP": scratch, "TEMP": scratch, "TMPDIR": scratch,
            "LX_DATA": str(Path(scratch) / "data"), "LX_LIBRARY_STORE": str(Path(scratch) / "library"),
        }
        before = {camera: api.hash_file(api.PHOTOS[camera]) for camera in ("d750", "d850", "xt5")}
        code = launch([*CARGO, "-p", "lx-app", "--", "--test-threads=1"], api.ROOT / "luminexis",
                      log, environment, idle_timeout=True)
        after = {camera: api.hash_file(api.PHOTOS[camera]) for camera in before}
        if before != after:
            raise RuntimeError("RAW SHA-256 changed")
    details = " ".join(line for line in log.read_text(encoding="utf-8", errors="replace").splitlines()
                       if line.startswith("test result:") or line.endswith(" ... FAILED"))
    append(f"- Cached lx-app native suite with serial test processes and 32 render workers. "
           f"Exit {displayed(code)}. Elapsed {time.monotonic()-start:.2f} s. RAW hashes matched. {details} Log {log}.")
    print("cached native suite", displayed(code), flush=True)


def xtrans_oracle_suite():
    fixture_source = Path("C:/Dev/LUMINEXIS/ports/lx-op-demosaic-xtrans/target/cref/fixtures")
    log = LOGS / "xtrans-staged-oracle.log"
    with api.gate("heavy"), tempfile.TemporaryDirectory(prefix="r6-oracle-", dir=api.WORK) as scratch:
        stage = Path(scratch)
        for name in ("lx-par", "lx-op-demosaic-xtrans"):
            shutil.copytree(api.ROOT / "ports" / name, stage / name, ignore=shutil.ignore_patterns("target"))
        port = stage / "lx-op-demosaic-xtrans"
        files = sorted(path for path in fixture_source.iterdir() if path.is_file())
        before = {path.name: api.hash_file(path) for path in files}
        fixtures = port / "target/cref/fixtures"
        fixtures.mkdir(parents=True)
        for path in files:
            shutil.copyfile(path, fixtures / path.name)
        if {name: api.hash_file(fixtures / name) for name in before} != before:
            raise RuntimeError("staged oracle SHA-256 differs")
        start = time.monotonic()
        code = launch(CARGO, port, log, api.environment() | ORACLES)
        if {path.name: api.hash_file(path) for path in files} != before:
            raise RuntimeError("source oracle changed")
    content = log.read_text(encoding="utf-8", errors="replace")
    details = " ".join(line for line in content.splitlines()
                       if line.startswith("test result:") or line.endswith(" ... FAILED"))
    append(f"- X-Trans suite with the {len(before)} staged shipped-oracle files. Exit {displayed(code)}. "
           f"{time.monotonic()-start:.2f} s. Source and staged fixture hashes checked. {details} Log {log}.")
    print("xtrans staged oracle", displayed(code), flush=True)


def trace_repro():
    environment = api.environment() | ORACLES | {"_NO_DEBUG_HEAP": "1", "LX_QUIET_CRASH": "1"}
    source = api.PHOTOS["d850"]
    for binary, version in ((BASE_TARGET / "release/examples/p844_develop.exe", "base"),
                            (api.DEVELOP_LX, "round6")):
        if not binary.is_file() or not DEBUGGER.is_file():
            append(f"- Stack replay {version} blocked by a missing executable.")
            continue
        output = LOGS / f"stack-replay-{version}.log"
        counts = Counter()
        capture = False
        with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-stack-", dir=api.WORK) as scratch:
            folder = Path(scratch)
            snapshot = folder / source.name
            before = api.hash_file(source)
            shutil.copyfile(source, snapshot)
            if api.hash_file(snapshot) != before:
                raise RuntimeError("RAW copy hash differs")
            with output.open("w", encoding="utf-8") as log:
                args = [snapshot, folder, "gpu", "fit", "1169", "782"]
                trace = folder / "launch.log"
                code = launch([binary, "plan", *args], api.ROOT, trace, environment)
                log.write(f"plan exit {displayed(code)}\n")
                for attempt in range(1, 21) if code == 0 else ():
                    child = subprocess.list2cmdline([str(arg) for arg in (binary, "sample", *args)])
                    code = launch([DEBUGGER, child], api.ROOT, trace, environment)
                    counts[displayed(code)] += 1
                    data = trace.read_text(encoding="utf-8", errors="replace")
                    log.write(f"debugger run {attempt} exit {displayed(code)}\n{data}\n")
                    log.flush()
                    for dump in folder.glob("lx-*.f32"):
                        dump.unlink()
                    if "P844_FAULT" in data and "P844_STACK" in data:
                        capture = True
                        break
                if api.hash_file(source) != before or api.hash_file(snapshot) != before:
                    raise RuntimeError("RAW SHA-256 changed")
        append(f"- Stack replay {version}, debugger with normal heap. Exits {dict(counts)}. "
               f"{'A fault stack was captured' if capture else 'No second-chance fault stack was captured'}. Log {output}.")
        print(version, dict(counts), capture, flush=True)


def harness_build(root, target, label, name, source, direct, round6=False, final=False, package="lx-pipe", cargo_targets=("--example", "p844_develop"), required_features=None):
    # Reuse the exact dependency graph from the successfully compiled benchmark
    # example. This also keeps the read-only base checkout unchanged.
    environment = api.environment() | {"CARGO_TARGET_DIR": str(target)}
    artifacts = LOGS / f"{name}-{label}-cargo.jsonl"
    command = ["cargo", "build", "--offline", "--locked", "--release", "-p", package,
               *cargo_targets, "--message-format=json"]
    code = check_build(f"{label} {name} dependency build", command, root / "luminexis",
                       environment, artifacts)
    if code:
        return None
    dependencies = {}
    paths = set()
    native_paths = set()
    for line in artifacts.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("reason") == "compiler-artifact":
            for filename in event.get("filenames", ()):
                artifact = Path(filename)
                if artifact.suffix in (".rlib", ".rmeta", ".dll"):
                    paths.add(artifact.parent)
                if artifact.suffix == ".rlib":
                    crate = event["target"]["name"].replace("-", "_")
                    needed = (required_features or {}).get(crate, ())
                    if set(needed).issubset(event.get("features", ())):
                        dependencies[crate] = artifact
        if event.get("reason") == "build-script-executed":
            native_paths.update(event.get("linked_paths", ()))
    if set(direct) - dependencies.keys():
        raise RuntimeError(f"{label} cargo artifact list missing {set(direct) - dependencies.keys()}")
    where = target / "round6-harness" / f"{name}-{label}"
    where.mkdir(parents=True, exist_ok=True)
    executable = where / (name + ".exe")
    args = ["--edition=2024", "--crate-name=p844_" + name.replace("-", "_"), "-Copt-level=3",
            str(source), "-o", str(executable)]
    if round6:
        args += ["--cfg", 'feature="round6"']
    if final:
        args += ["--cfg", 'feature="final"']
    args += [f"--extern={name}={dependencies[name]}" for name in direct]
    args += [f"-Ldependency={path}" for path in sorted(paths)]
    args += [f"-L{path}" for path in sorted(native_paths)]
    response = where / "rustc.args"
    response.write_text("\n".join(args) + "\n", encoding="utf-8")
    for attempt in (1, 2):
        output = LOGS / f"{name}-{label}-build-{attempt}.log"
        code = check_build(f"{label} {name} harness build {attempt}", ["rustc", f"@{response}"],
                           root / "luminexis", environment, output)
        if code == 0:
            return executable
        if code != 0xC0000005 and "status_access_violation" not in output.read_text(encoding="utf-8", errors="replace").casefold():
            break
    return None


def picture_build(root, target, label):
    return harness_build(root, target, label, "pictures", api.HERE / "r6_pictures.rs",
                         ("lx_core", "lx_history", "lx_pipe", "lx_par", "lx_op_colorout",
                          "lx_op_finalscale", "bytemuck", "wgpu", "pollster"), label == "round6")


def matrix_build():
    source = api.ROOT / "luminexis/crates/lx-pipe/examples/p844_develop.rs"
    text = source.read_text(encoding="utf-8")
    # Base exposes a resize option on its GPU Lab entry point. This benchmark
    # requests the original export size on both APIs.
    call = "resident.render_lab(pipe, &source, &history)?"
    if call in text:
        if text.count(call) != 1:
            raise RuntimeError("Unexpected number of native export calls")
        source = LOGS / "p844_develop_base.rs"
        source.write_text(text.replace(call, "resident.render_lab(pipe, &source, &history, None)?"),
                          encoding="utf-8")
    direct = ("lx_core", "lx_history", "lx_pipe", "lx_par", "lx_op_colorout",
              "lx_op_finalscale", "lx_op_colorbalancergb", "sha2", "tiff", "bytemuck")
    binary = harness_build(BASE, BASE_TARGET, "base", "develop", source, direct)
    if binary is None:
        raise SystemExit(1)
    print(binary, flush=True)


def picture_run(binary, photo, folder, backend, variant, environment):
    folder.mkdir(exist_ok=True)
    log = folder / "frames.log"
    code = launch([binary, photo, folder, backend, variant], api.ROOT, log, environment)
    report = log.read_text(encoding="utf-8", errors="replace")
    frames = {}
    for line in report.splitlines():
        if line.startswith("A_FRAME\t"):
            _, name, w, h = line.split("\t")
            frames[name] = (int(w), int(h))
    return code, frames, report


def picture_compare(binary, left, right, identity, gate, log, environment):
    a, w, h = left
    b, w2, h2 = right
    if (w, h) != (w2, h2):
        log.write(f"{identity} size differs {w}x{h} vs {w2}x{h2}\n")
        return False
    result = subprocess.run([binary, "compare", a, b, str(w), gate], env=environment,
                            creationflags=api.NO_WINDOW, capture_output=True, text=True,
                            errors="replace", timeout=120)
    log.write(f"{identity} exit {displayed(result.returncode)} {result.stdout}{result.stderr}")
    return result.returncode == 0


def frame_pair(result, folder, name):
    w, h = result[1][name]
    return folder / f"{name}.f32", w, h


def pictures(only=None):
    base = picture_build(BASE, BASE_TARGET, "base")
    r6 = picture_build(api.ROOT, api.WORK, "round6")
    if not r6:
        append("- Picture tests blocked because the fresh round 6 picture executable did not build.")
        return
    environment = api.environment() | ORACLES | {"LX_QUIET_CRASH": "1"}
    for camera in ("d750", "d850", "xt5"):
        raw = api.PHOTOS[camera]
        for variant in ("default", "off", "max", "masked"):
            if only is not None and (camera, variant) != only:
                continue
            pass_name = "repeat" if only else "final"
            logfile = LOGS / f"pictures-{pass_name}-{camera}-{variant}.log"
            checks = Counter()
            failures = []
            exits = {}
            with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-pixels-", dir=api.WORK) as work:
                folder = Path(work)
                photo = folder / raw.name
                before = api.hash_file(raw)
                shutil.copyfile(raw, photo)
                if api.hash_file(photo) != before:
                    raise RuntimeError("RAW copy hash differs")
                with logfile.open("w", encoding="utf-8") as log:
                    log.write(f"RAW SHA-256 before {before}\n")
                    outcomes = {}
                    try:
                        paths = {"base-cpu": (base, "cpu"), "cpu": (r6, "cpu"),
                                 "gpu": (r6, "gpu"), "fallback": (r6, "fallback")}
                        for name, (binary, backend) in paths.items():
                            if binary is None:
                                continue
                            sub = folder / name
                            result = picture_run(binary, photo, sub, backend, variant, environment)
                            outcomes[name] = result
                            exits[name] = displayed(result[0])
                            log.write(f"{name} exit {exits[name]}\n{result[2]}\n")
                            log.flush()
                            if result[0]:
                                failures.append(f"{name} render exit {exits[name]}")
                            for frame in result[1]:
                                reference = f"{frame}-full-crop"
                                if reference not in result[1]:
                                    continue
                                identity = f"{name} {frame} against own full crop"
                                ok = picture_compare(r6, frame_pair(result, sub, frame),
                                                     frame_pair(result, sub, reference), identity,
                                                     "bits" if backend == "cpu" else "perceptual",
                                                     log, environment)
                                checks["region"] += 1
                                if not ok:
                                    failures.append(identity)
                            for line in result[2].splitlines():
                                if line.startswith("A_TEXTURE\t"):
                                    _, region, count, unequal, max_code = line.split("\t")
                                    checks["published texture"] += 1
                                    if int(max_code):
                                        failures.append(f"{name} {region} texture ({unequal}/{count} unequal, max {max_code}/255)")
                            if name == "cpu":
                                reference_name = "base-cpu"
                            elif name in ("gpu", "fallback"):
                                reference_name = "cpu"
                            else:
                                continue
                            if reference_name not in outcomes:
                                failures.append(f"{name} reference {reference_name} missing")
                                continue
                            reference = outcomes[reference_name]
                            for frame in sorted(set(reference[1]) | set(result[1])):
                                if "-published" in frame:
                                    continue
                                identity = f"{name} {frame} against {reference_name}"
                                if frame not in reference[1] or frame not in result[1]:
                                    failures.append(identity + " (output missing)")
                                    continue
                                ok = picture_compare(r6, frame_pair(result, sub, frame),
                                                     frame_pair(reference, folder / reference_name, frame),
                                                     identity, "bits" if name == "cpu" else "perceptual",
                                                     log, environment)
                                checks["cross-engine" if name != "cpu" else "base identity"] += 1
                                if not ok:
                                    failures.append(identity)
                            if name == "cpu" and base is not None:
                                for dump in (folder / "base-cpu").glob("*.f32"):
                                    dump.unlink()
                            if name in ("gpu", "fallback"):
                                for dump in sub.glob("*.f32"):
                                    dump.unlink()
                    finally:
                        after = api.hash_file(raw)
                        log.write(f"RAW SHA-256 after {after}\n")
                        if after != before or api.hash_file(photo) != before:
                            raise RuntimeError("RAW SHA-256 changed")
            summary = "; ".join(failures) if failures else "all exercised comparisons passed"
            append(f"- Corrected pictures {camera.upper()} {variant}. Exits {exits}. Checks {dict(checks)}. "
                   f"{summary}. Log {logfile}.")
            print(camera, variant, exits, dict(checks), f"{len(failures)} failures", flush=True)


def masked_gpu_replay():
    binary = LOGS / "pictures-round6/p844-r6-pictures.exe"
    source = api.PHOTOS["xt5"]
    output = LOGS / "pictures-xt5-masked-gpu-replay.log"
    environment = api.environment() | {"LX_QUIET_CRASH": "1", "_NO_DEBUG_HEAP": "1"}
    exits = {}
    rendered = {}
    with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-mask-replay-", dir=api.WORK) as scratch:
        folder = Path(scratch)
        photo = folder / source.name
        before = api.hash_file(source)
        shutil.copyfile(source, photo)
        if api.hash_file(photo) != before:
            raise RuntimeError("RAW copy hash mismatch")
        with output.open("w", encoding="utf-8") as log:
            for mode in ("gpu", "fallback"):
                exits[mode] = []
                for index in range(1, 4):
                    destination = folder / "frames"
                    destination.mkdir(exist_ok=True)
                    command = list(map(str, (binary, photo, destination, mode, "masked")))
                    observed = [DEBUGGER, subprocess.list2cmdline(command)]
                    detail = folder / "child.log"
                    code = launch(observed, api.ROOT, detail, environment)
                    exits[mode].append(displayed(code))
                    content = detail.read_text(encoding="utf-8", errors="replace")
                    log.write(f"{mode} attempt {index} exit {displayed(code)}\n{content}\n")
                    log.flush()
                    rendered[mode] = sum(line.startswith("A_FRAME\t") for line in content.splitlines())
                    for frame in destination.glob("*.f32"):
                        frame.unlink()
                    if code == 0 or "P844_FAULT" in content:
                        break
            final = api.hash_file(source)
            log.write(f"RAW SHA-256 before {before}\nRAW SHA-256 after {final}\n")
            if before != final or api.hash_file(photo) != before:
                raise RuntimeError("RAW SHA-256 changed")
    append(f"- X-T5 masked Vulkan watchdog and fault replay. Exits {exits}. "
           f"Last emitted frame counts {rendered}. Stack and RAW hashes in {output}.")
    print("X-T5 masked retry", exits, rendered, flush=True)

def loss_retry():
    import re

    suite = (LOGS / "offscreen-device-loss.log").read_text(encoding="utf-8", errors="replace")
    match = re.search(r"Running tests[\\/]device_loss_paint[.]rs \(([^\r\n]+[.]exe)\)", suite)
    if not match:
        raise RuntimeError("no path for the already-built device-loss test binary")
    binary = Path(match[1]).resolve()
    if not binary.is_relative_to(api.WORK.resolve()) or not binary.is_file():
        raise RuntimeError("device-loss test binary did not resolve inside the task target")
    if (api.HERE / "win_crash_probe.c").stat().st_mtime_ns > DEBUGGER.stat().st_mtime_ns:
        if not debugger():
            raise RuntimeError("rebuilt debugger self-check failed")
    log_path = LOGS / "offscreen-zoom-loss-replay.log"
    if log_path.exists():
        log_path.replace(LOGS / "offscreen-zoom-loss-first.log")
    original = api.PHOTOS["d750"]
    before = api.hash_file(original)
    exits = {}
    with api.gate("bench"), log_path.open("w", encoding="utf-8") as log:
        for engine in ("native", "native-vulkan"):
            exits[engine] = []
            for trial in range(1, 6):
                with tempfile.TemporaryDirectory(prefix="r6-zoom-loss-", dir=api.WORK, ignore_cleanup_errors=True) as tmp:
                    path = Path(tmp)
                    environment = api.environment() | ORACLES | {
                        "LX_TEST_RENDER_ENGINE": engine, "LX_P840_JOB_LOSS": "zoom",
                        "LX_DATA": tmp, "LX_LIBRARY_STORE": str(path / "library"),
                        "_NO_DEBUG_HEAP": "1", "LX_QUIET_CRASH": "1",
                    }
                    args = [binary, "--exact", "worker_survives_loss_during_gpu_jobs", "--nocapture"]
                    cmd = [DEBUGGER, subprocess.list2cmdline([str(arg) for arg in args])]
                    log_file = path / "child.log"
                    code = launch(cmd, api.ROOT / "luminexis", log_file, environment)
                    exits[engine].append(displayed(code))
                    log.write(f"{engine} zoom-loss run {trial} exit {displayed(code)}\n")
                    log.write(log_file.read_text(encoding="utf-8", errors="replace"))
                    log.flush()
        after = api.hash_file(original)
        log.write(f"RAW SHA-256 before {before}\nRAW SHA-256 after {after}\n")
        if before != after:
            raise RuntimeError("RAW changed")
    append(f"- Offscreen zoom device-loss replay, five debugger launches per engine. "
           f"Exits {exits}. Full stack and original hash in {log_path}.")
    print("device-loss zoom", exits, flush=True)


def resize_control():
    binary = LOGS / "pictures-base/p844-r6-pictures.exe"
    comparator = LOGS / "pictures-round6/p844-r6-pictures.exe"
    environment = api.environment() | {"LX_QUIET_CRASH": "1"}
    for camera in ("d750", "d850", "xt5"):
        source = api.PHOTOS[camera]
        output = LOGS / f"resize-control-base-{camera}.log"
        with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-resize-", dir=api.WORK) as scratch:
            root = Path(scratch)
            photo = root / source.name
            before = api.hash_file(source)
            shutil.copyfile(source, photo)
            if api.hash_file(photo) != before:
                raise RuntimeError("RAW copy hash differs")
            with output.open("w", encoding="utf-8") as log:
                log.write(f"RAW SHA-256 before {before}\n")
                results = {}
                for backend in ("cpu", "gpu"):
                    results[backend] = picture_run(binary, photo, root / backend, backend, "off", environment)
                    result = results[backend]
                    log.write(f"base {backend} exit {displayed(result[0])}\n{result[2]}\n")
                frame = "export-resized"
                if all(frame in item[1] for item in results.values()):
                    okay = picture_compare(comparator, frame_pair(results["cpu"], root / "cpu", frame),
                                           frame_pair(results["gpu"], root / "gpu", frame),
                                           "base GPU resized against base CPU", "perceptual", log, environment)
                    status = "frame proof passed" if okay else "frame proof failed"
                else:
                    status = "resized frame missing"
                after = api.hash_file(source)
                log.write(f"RAW SHA-256 after {after}\n")
                if before != after or api.hash_file(photo) != after:
                    raise RuntimeError("RAW SHA-256 changed")
        codes = {engine: displayed(result[0]) for engine, result in results.items()}
        append(f"- Base resized-export control {camera.upper()}. {status}. Process exits {codes}. "
               f"Complete pixel counts and original hashes in {output}.")
        print(camera, "base resized", status, flush=True)


def clock_probe():
    import ctypes
    import threading

    library = ctypes.WinDLL("nvml.dll")
    handle = ctypes.c_void_p()
    if library.nvmlInit_v2() != 0:
        raise RuntimeError("could not initialize read-only NVML sampling")
    try:
        if library.nvmlDeviceGetHandleByIndex_v2(0, ctypes.byref(handle)) != 0:
            raise RuntimeError("no NVIDIA device at NVML index 0")
        source = api.PHOTOS["d750"]
        report = LOGS / "gpu-clock-probe.log"
        with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-clock-", dir=api.WORK) as temp:
            folder = Path(temp)
            snapshot = folder / source.name
            initial = api.hash_file(source)
            shutil.copyfile(source, snapshot)
            if api.hash_file(snapshot) != initial:
                raise RuntimeError("RAW copy hash differs")
            environment = api.environment() | {"LX_QUIET_CRASH": "1"}
            native = (("base", BASE_TARGET / "release/examples/p844_develop.exe"), ("round6", api.DEVELOP_LX))
            args = [snapshot, folder, "gpu", "contrast", "1169", "782"]
            config, cache = folder / "config", folder / "cache"
            config.mkdir()
            cache.mkdir()
            opencl = [api.DEVELOP_DT, snapshot, api.S4 / "install/share/darktable",
                      api.S4 / "install/lib/darktable", config, cache, folder, "gpu", "contrast", "sample"]
            with report.open("w", encoding="utf-8") as log:
                log.write(f"RAW SHA-256 before {initial}\n")
                plan = launch([api.DEVELOP_LX, "plan", *args], api.ROOT, folder / "plan.log", environment)
                log.write(f"plan exit {displayed(plan)}\n")
                if plan:
                    raise RuntimeError(f"noise probe plan exited {displayed(plan)}")
                engines = [(name, [binary, "sample", *args]) for name, binary in native]
                engines.insert(1, ("opencl", opencl))
                for name, command in engines:
                    for trial in range(1, 9):
                        # Timing probes are separate from the seven-pair totals.
                        # The two remaining trials capture device timestamps and compiler activity.
                        diagnostic = trial > 6
                        env = environment | ({"LX_PIPELINE_PROBE_GPU_TIMINGS": "1"} if diagnostic else {})
                        marks = []
                        readings = []
                        stop = threading.Event()

                        def sample():
                            while not stop.is_set():
                                clock = ctypes.c_uint()
                                state = ctypes.c_int()
                                if library.nvmlDeviceGetClockInfo(handle, 0, ctypes.byref(clock)) == 0:
                                    library.nvmlDeviceGetPerformanceState(handle, ctypes.byref(state))
                                    readings.append((time.monotonic_ns(), clock.value, state.value))
                                stop.wait(0.005)

                        def read_output(child):
                            for line in child.stdout:
                                if any(tag in line for tag in ("P844_BEGIN", "P844_TIME", "native graph", "compile")):
                                    marks.append((time.monotonic_ns(), line.rstrip()))

                        start = time.monotonic_ns()
                        sampler = threading.Thread(target=sample)
                        sampler.start()
                        try:
                            with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                                  text=True, errors="replace", creationflags=api.NO_WINDOW) as child:
                                reader = threading.Thread(target=read_output, args=(child,))
                                reader.start()
                                try:
                                    code = child.wait(timeout=570)
                                except subprocess.TimeoutExpired:
                                    child.kill()
                                    child.wait(timeout=10)
                                    code = "timeout"
                                reader.join()
                        finally:
                            stop.set()
                            sampler.join()
                        log.write(f"{name} trial {trial} diagnostic={diagnostic} exit {displayed(code)}\n")
                        for timestamp, message in marks:
                            log.write(f"marker {(timestamp-start)/1e6:.3f} ms {message}\n")
                        for timestamp, mhz, state in readings:
                            log.write(f"clock {(timestamp-start)/1e6:.3f} ms {mhz} MHz P{state}\n")
                        log.flush()
                        for pattern in ("lx-*.f32", "dt-*.f32"):
                            for dump in folder.glob(pattern):
                                dump.unlink()
                after = api.hash_file(source)
                log.write(f"RAW SHA-256 after {after}\n")
                if after != initial or api.hash_file(snapshot) != initial:
                    raise RuntimeError("RAW SHA-256 changed")
        append(f"- GPU variance probe. D750 1080p contrast on both revisions and darktable OpenCL. "
               f"Read-only NVML graphics clock and P-state at roughly 5 ms intervals, with render markers and two timestamp-profiled launches per revision. Log {report}.")
        print("clock probe", report, flush=True)
    finally:
        library.nvmlShutdown()


def isolated_demosaic(final=False):
    from develop_matrix import MachineBusy, wait_quiet

    reference = api.NATIVE
    for revision, root, target in (("base", BASE, BASE_TARGET), ("final" if final else "round6", api.ROOT, api.WORK)):
        command = ["cargo", "build", "--offline", "--locked", "--release",
                   "--manifest-path", root / "bench/p844/Cargo.toml"]
        status = check_build(f"{revision} isolated demosaic build", command, root,
                             api.environment() | {"CARGO_TARGET_DIR": str(target)},
                             LOGS / f"demosaic-build-{revision}.log")
        if status:
            continue
        binary = target / "release/p844-native.exe"
        if final:
            fixed = LOGS / "pinned/p844-native.exe"
            fixed.parent.mkdir(exist_ok=True)
            shutil.copyfile(binary, fixed)
            binary = fixed
        api.NATIVE = binary
        try:
            for camera in ("d750", "xt5"):
                report = LOGS / f"r6-demosaic-{revision}-{camera}.log"
                rounds = []
                with api.gate("bench"), report.open("w", encoding="utf-8") as log:
                    try:
                        for attempt in range(2):
                            with tempfile.TemporaryDirectory(prefix="r6-demosaic-", dir=api.WORK) as folder:
                                if final:
                                    wait_quiet(api, log)
                                else:
                                    log.write(f"CPU load before attempt {attempt+1}: {api.require_idle_cpu():.2%}\n")
                                evidence = api.series(camera, "sample", Path(folder), log)
                            rounds.append(evidence)
                            if final:
                                append(f"- {revision} {camera.upper()} CPU demosaic attempt {attempt+1}. "
                                       f"{json.dumps(evidence)}. Log {report}.")
                            if evidence["status"] != "noisy":
                                break
                    except MachineBusy as exc:
                        append(f"- {revision} {camera.upper()} CPU demosaic stopped. {exc}. Log {report}.")
                        raise SystemExit(3)
                    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as exc:
                        rounds.append({"status": "blocked", "reason": str(exc)})
                append(f"- {revision} {camera.upper()} CPU demosaic. {json.dumps(rounds)}. Log {report}.")
                print(revision, camera, rounds, flush=True)
        finally:
            api.NATIVE = reference


def app_runs():
    executables = {}
    for label, root, target in (("base", BASE, BASE_TARGET), ("round6", api.ROOT, api.WORK)):
        code = check_build(f"{label} offscreen app build",
                           ["cargo", "build", "--offline", "--locked", "--release", "-p", "lx-app", "--bin", "lx-app"],
                           root / "luminexis", api.environment() | {"CARGO_TARGET_DIR": str(target)},
                           LOGS / f"app-{label}-build.log")
        if not code:
            executables[label] = target / "release/lx-app.exe"
    import re
    import statistics
    patterns = {
        "zoom": re.compile(r"first 100% ([\d.]+) ms"),
        "loupe": re.compile(r"first Z to offscreen presentation ([\d.]+) ms"),
    }
    for camera in ("d750", "d850", "xt5"):
        raw = api.PHOTOS[camera]
        for backend in ("cpu", "gpu"):
            for case, pattern in patterns.items():
                report = LOGS / f"app-{camera}-{backend}-{case}.log"
                times = {label: [] for label in executables}
                exits = {label: [] for label in executables}
                rectangles = {label: set() for label in executables}
                with api.gate("bench"), tempfile.TemporaryDirectory(prefix="r6-app-", dir=api.WORK) as temp:
                    root = Path(temp)
                    before = api.hash_file(raw)
                    photo = root / raw.name
                    shutil.copyfile(raw, photo)
                    if api.hash_file(photo) != before:
                        raise RuntimeError("RAW snapshot hash differs")
                    with report.open("w", encoding="utf-8") as log:
                        log.write(f"RAW SHA-256 before {before}\n")
                        try:
                            log.write(f"CPU load before group {api.require_idle_cpu():.2%}\n")
                            for index in range(5):
                                order = list(executables)
                                if index % 2:
                                    order.reverse()
                                for label in order:
                                    with tempfile.TemporaryDirectory(prefix="app-", dir=root) as profile:
                                        env = api.environment() | {
                                            "LX_DATA": profile, "LX_ADVICE_PROFILE": "1",
                                            "LX_BENCH_W": "1920", "LX_BENCH_H": "1080", "LX_BENCH_SCALE": "1",
                                            "LX_QUIET_CRASH": "1",
                                        }
                                        if backend == "cpu":
                                            env["LX_PIPELINE"] = "native-cpu"
                                        result_log = root / "child.log"
                                        code = launch([executables[label], f"--bench-{case}", photo],
                                                      api.ROOT, result_log, env)
                                        result = result_log.read_text(encoding="utf-8", errors="replace")
                                        exits[label].append(displayed(code))
                                        log.write(f"{label} run {index+1} exit {displayed(code)}\n{result}\n")
                                        timing = pattern.search(result)
                                        if not code and timing:
                                            times[label].append(float(timing.group(1)))
                                            rect = re.search(r"detail visible=[^\n]+ work=(\[[^\]]+\]) published=(\[[^\]]+\])", result)
                                            if rect:
                                                rectangles[label].add(f"{rect[1]} ? {rect[2]}")
                                            else:
                                                legacy = re.search(r"detail visible=[^\n]+", result)
                                                if legacy:
                                                    rectangles[label].add(legacy[0])
                                        elif not code:
                                            log.write("No valid first-presentation result.\n")
                                        log.flush()
                        finally:
                            after = api.hash_file(raw)
                            log.write(f"RAW SHA-256 after {after}\n")
                            if before != after or api.hash_file(photo) != before:
                                raise RuntimeError("RAW SHA-256 changed")
                summary = {label: [min(values), statistics.median(values), max(values)]
                           for label, values in times.items() if len(values) == 5}
                rects = {label: sorted(rects) for label, rects in rectangles.items()}
                append(f"- Offscreen presentation {camera.upper()} {backend.upper()} {case}. "
                       f"Min/median/max ms {summary}. Individual ms {times}. Exits {exits}. "
                       f"First request work and published rectangles {rects}. Log {report}.")
                print(camera, backend, case, summary, flush=True)


if __name__ == "__main__":
    LOGS.mkdir(parents=True, exist_ok=True)
    actions = {
        "crash": crash_cases,
        "suites": suites,
        "pictures": pictures,
        "trace": trace_repro,
        "targeted": targeted_suites,
        "app": app_runs,
        "oracle": xtrans_oracle_suite,
        "clocks": clock_probe,
        "matrix-build": matrix_build,
        "demosaic": isolated_demosaic,
        "native-suite": cached_native_suite,
        "resize-base": resize_control,
        "mask-retry": masked_gpu_replay,
        "loss-retry": loss_retry,
        "masked-pictures": lambda: pictures(("xt5", "masked")),
    }
    for step in sys.argv[1:] or ("crash", "suites"):
        actions[step]()
