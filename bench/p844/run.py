"""P8-44 isolated CPU demosaic. Windows runner, portable native stage executable."""
import argparse
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
import random
import re
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
WORK = Path("D:/Dev-temp/luminexis/P8-44/target")
GATE = WORK.parents[1] / "bench_gate.py"
PYTHON = Path("C:/msys64/ucrt64/bin/python.exe")
UCRT = PYTHON.parent
S4 = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build")
CORPUS = Path("C:/Dev/LUMINEXIS_data/corpus")
PHOTOS = {
    "d750": CORPUS / "nikon/Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    "d850": CORPUS / "nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    "xt5": CORPUS / "fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
    "s2pro": CORPUS / "rawspeed/fujifilm/Fujifilm_-_FinePix_S2Pro_-_3_2.RAF",
}
NATIVE = WORK / "release/p844-native.exe"
ORACLE = WORK / "p844-dt.exe"
DEVELOP_DT = WORK / "p844-dt-develop.exe"
DEVELOP_LX = WORK / "release/examples/p844_develop.exe"
NO_WINDOW = subprocess.CREATE_NO_WINDOW


def run(args, **kwargs):
    return subprocess.run(args, check=True, timeout=590, creationflags=NO_WINDOW, **kwargs)


def hash_file(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


class MemoryStatus(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("load", wintypes.DWORD)] + [
        (name, ctypes.c_ulonglong)
        for name in ("total", "available", "page_total", "page_available", "virtual_total",
                     "virtual_available", "extended_available")
    ]


def require_memory():
    status = MemoryStatus()
    status.size = ctypes.sizeof(status)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
        raise ctypes.WinError()
    if status.available < 24 * 1024**3:
        raise RuntimeError(f"requires 24 GiB available RAM, got {status.available / 1024**3:.1f} GiB")


def require_idle_cpu():
    def snapshot():
        values = [ctypes.c_ulonglong() for _ in range(3)]
        if not ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(v) for v in values)):
            raise ctypes.WinError()
        return [v.value for v in values]

    loads = []
    for _ in range(3):
        first = snapshot()
        time.sleep(2)
        idle, kernel, user = (right - left for left, right in zip(first, snapshot()))
        load = 1 - idle / (kernel + user)
        # An idle game client holds this machine near 5-8%; load is logged per group.
        if load <= 0.10:
            return load
        loads.append(f"{load:.1%}")
    raise RuntimeError(f"background CPU load exceeded 10% in three checks: {', '.join(loads)}")


@contextmanager
def gate(kind):
    last_report = 0.0
    try:
        while True:
            command = [PYTHON, GATE, kind, "P8-44", "0"]
            status = subprocess.run(command, timeout=25, creationflags=NO_WINDOW).returncode
            if status == 0:
                others = [
                    path for path in GATE.parent.joinpath("gate").glob("heavy-*")
                    if path.name != "heavy-P8-44" and path.exists()
                    and time.time() - path.stat().st_mtime < 3600
                ] if kind == "heavy" else []
                if not others:
                    break
                run([PYTHON, GATE, "done", "P8-44"])
            if status not in (0, 1):
                raise RuntimeError(f"gate exited {status}")
            now = time.monotonic()
            if now - last_report >= 15:
                print(f"machine gate busy for {kind}. Retrying P8-44.", flush=True)
                last_report = now
            time.sleep(random.uniform(0.9, 2.2))
        require_memory()
        yield
    finally:
        run([PYTHON, GATE, "done", "P8-44"])


def environment():
    env = dict(os.environ)
    for key in ("OMP_THREAD_LIMIT", "OMP_PLACES", "OMP_PROC_BIND", "GOMP_CPU_AFFINITY",
                "KMP_AFFINITY", "LX_PIPELINE", "RAYON_NUM_THREADS",
                "LX_PIPE_STAGE_MS", "LX_PIPELINE_PROBE_GPU_TIMINGS", "LX_PIPE_MEMORY"):
        env.pop(key, None)
    env.update(OMP_NUM_THREADS="32", OMP_DYNAMIC="FALSE", LX_THREADS="32",
               CARGO_TARGET_DIR=str(WORK),
               PATH=f"{S4 / 'install/bin'};{UCRT};{env['PATH']}")
    return env


def build(c_only=False, develop_only=False, cpu_module_probe=False, parallel_compare=False,
          gpu_module_probe=False, jpeg_oracle=None):
    sys.dont_write_bytecode = True
    from build_float_pipe import build_float_pipe

    with gate("heavy"):
        env = environment()
        src = S4 / "src/src"
        packages = ("gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 "
                    "libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl "
                    "libjpeg libtiff-4 exiv2 libraw")
        flags = run([UCRT / "pkg-config.exe", "--cflags", *packages.split()],
                    env=env, capture_output=True, text=True).stdout.split()
        libs = run([UCRT / "pkg-config.exe", "--libs", "glib-2.0", "gobject-2.0", "gmodule-2.0"],
                   env=env, capture_output=True, text=True).stdout.split()
        with tempfile.TemporaryDirectory(prefix="gcc-", dir=WORK) as tmp:
            gcc_env = dict(env, TMP=tmp, TEMP=tmp, TMPDIR=tmp)
            headers = [S4 / "build/bin", src, src / "external/LuaAutoC",
                       src / "external/whereami/src", src / "external/OpenCL",
                       src / "external", UCRT.parent / "include/GraphicsMagick"]
            if not develop_only:
                run([UCRT / "gcc.exe", "-DHAVE_CONFIG_H", "-DHAVE_OPENCL", "-DUSE_LUA",
                     "-D_USE_MATH_DEFINES", "-D__USE_MINGW_ANSI_STDIO=1", "-std=gnu99", "-O2",
                     "-fopenmp", *[f"-I{path.as_posix()}" for path in headers], *flags,
                     HERE / "dt_demosaic.c", S4 / "install/bin/libdarktable.dll", *libs,
                     "-o", ORACLE], env=gcc_env)
            if jpeg_oracle is None:
                shadow = build_float_pipe(run, S4, Path(tmp), gcc_env, cpu_module_probe, gpu_module_probe)
                comparison = ["-DP859_PARALLEL_COMPARE"] if parallel_compare else []
                run([UCRT / "gcc.exe", "-DHAVE_CONFIG_H", "-DHAVE_OPENCL", "-DUSE_LUA",
                     "-D_USE_MATH_DEFINES", "-D__USE_MINGW_ANSI_STDIO=1", "-std=gnu99", "-O2",
                     "-fopenmp", *[f"-I{path.as_posix()}" for path in headers], *flags,
                     "-DP844_FLOAT_TERMINAL", *comparison, HERE / "dt_develop.c", shadow,
                     S4 / "install/bin/libdarktable.dll", *libs, "-ltiff", "-llcms2",
                     "-o", DEVELOP_DT], env=gcc_env)
            else:
                run([UCRT / "gcc.exe", "-DHAVE_CONFIG_H", "-DHAVE_OPENCL", "-DUSE_LUA",
                     "-D_USE_MATH_DEFINES", "-D__USE_MINGW_ANSI_STDIO=1", "-std=gnu99", "-O2",
                     "-fopenmp", *[f"-I{path.as_posix()}" for path in headers], *flags,
                     HERE.parent / "p863/jpeg_export.c", S4 / "install/bin/libdarktable.dll",
                     *libs, "-ljpeg", "-llcms2", "-o", jpeg_oracle], env=gcc_env)
        if c_only or develop_only:
            return
        run(["cargo", "build", "--offline", "--locked", "--release", "--manifest-path", HERE / "Cargo.toml"],
            env=env, cwd=ROOT)
        run(["cargo", "build", "--offline", "--locked", "--release",
             "-p", "lx-pipe", "--example", "p844_develop"], env=env, cwd=ROOT / "luminexis")
        print(f"Shipped DLL SHA-256 {hash_file(S4 / 'install/bin/libdarktable.dll')}", flush=True)


def record(tag, output):
    lines = [line for line in output.splitlines() if line.startswith(tag + "\t")]
    if len(lines) != 1:
        raise ValueError(f"expected one {tag} line")
    return lines[0].split("\t")[1:]


def run_pair(folder, photo, fixture, label, order, mode, log, backend="cpu", before_sample=None):
    output = {engine: folder / f"{engine}.f32" for engine in order}
    config, cache = folder / "config", folder / "cache"
    config.mkdir(exist_ok=True)
    cache.mkdir(exist_ok=True)
    env = environment()
    args = {
        "dt": [ORACLE, photo, S4 / "install/share/darktable", S4 / "install/lib/darktable",
               config, cache, fixture if mode == "proof" else "-", output["dt"], mode],
        "lx": [NATIVE, fixture, output["lx"], mode],
    }

    if backend == "gpu":
        args["dt"].append("gpu")
        args["lx"] = [DEVELOP_LX, "gpu-demosaic", fixture, output["lx"], mode]

    def execute(command, name):
        result = subprocess.run(
            command, env=env, capture_output=True, text=True, errors="replace",
            timeout=590, creationflags=NO_WINDOW,
        )
        # Preserve failures and comparison evidence. Raw durations stay in memory until parity passes.
        safe = "\n".join(line for line in result.stdout.splitlines() if not line.startswith("P844_NS\t"))
        log.write(f"{label} {name}\n{safe}\n{result.stderr}\n")
        log.flush()
        result.check_returncode()
        return result.stdout

    values = {}
    for engine in order:
        if mode == "sample" and before_sample is not None:
            before_sample()
        values[engine] = execute(args[engine], engine)
    dt = record("P844", values["dt"])
    lx = record("P844", values["lx"])
    if dt != lx or len(dt) != 9 or dt[:1] != ["demosaic"] or dt[2:4] != [backend, "32"]:
        raise RuntimeError("demosaic work records differ")
    if backend == "gpu":
        dt_device, lx_device = [record("P844_ADAPTER", values[engine])[0].casefold()
                                for engine in ("dt", "lx")]
        if not adapter_id(dt_device) or adapter_id(dt_device) != adapter_id(lx_device):
            raise RuntimeError(f"demosaic GPU adapter mismatch: {dt_device} and {lx_device}")
    if mode == "proof" and dt[-1] != hash_file(fixture):
        raise RuntimeError("fixture differs from the Darktable input")
    x, y, width, height, scale = map(int, dt[4].split(","))
    if (x, y, scale) != (0, 0, 1) or min(width, height) < 24:
        raise ValueError("unexpected ROI")
    if mode == "proof":
        log.write(f"output SHA-256 DT {hash_file(output['dt'])} LX {hash_file(output['lx'])}\n")
    execute([NATIVE, "--compare", output["dt"], output["lx"], str(width * height)], "parity")
    for path in output.values():
        path.unlink()
    if mode == "sample":
        ns = {engine: int(record("P844_NS", value)[0]) for engine, value in values.items()}
        if any(value <= 0 for value in ns.values()):
            raise ValueError("invalid in-process duration")
        return ns
    return None


def series(camera, mode, group, log, backend="cpu"):
    source = PHOTOS[camera]
    album = group / "input"
    album.mkdir()
    photo = album / source.name
    fixture = group / "mosaic.f32"
    initial = hash_file(source)
    log.write(f"raw SHA-256 before {initial}\n")
    try:
        shutil.copyfile(source, photo)
        if hash_file(photo) != initial:
            raise RuntimeError("RAW snapshot differs from corpus")
        try:
            run_pair(group, photo, fixture, "proof", ("dt", "lx"), "proof", log, backend)
        except (ValueError, RuntimeError, subprocess.SubprocessError) as first_error:
            log.write(f"repeating failed demosaic proof: {first_error}\n")
            try:
                run_pair(group, photo, fixture, "repeat proof", ("dt", "lx"), "proof", log, backend)
            except (ValueError, RuntimeError, subprocess.SubprocessError) as repeat:
                raise RuntimeError(f"reproduced demosaic proof failure: {repeat}") from first_error
            raise RuntimeError(f"unstable demosaic proof: first attempt failed, repeat passed: {first_error}") from first_error
        if mode == "proof":
            return {"status": "parity verified"}
        if backend == "gpu":
            return {"status": "blocked", "reason": "paired kernel/transfer split is not exposed by the native GPU evaluator"}
        samples = {"dt": [], "lx": []}
        for i in range(7):
            order = ("lx", "dt") if i % 2 == 0 else ("dt", "lx")
            pair = run_pair(group, photo, fixture, f"pair {i + 1}", order, "sample", log, backend)
            for engine, elapsed in pair.items():
                samples[engine].append(elapsed)
        median = {engine: statistics.median(values) for engine, values in samples.items()}
        span = {engine: max(values) - min(values) for engine, values in samples.items()}
        noisy = any(span[engine] > 0.15 * value for engine, value in median.items())
        return {"status": "noisy" if noisy else "verified measurement",
                "accounting": "CPU demosaic call; fixture I/O and zero-fill outside interval", "ns": {
            engine: {"min": min(values), "median": median[engine], "max": max(values)}
            for engine, values in samples.items()
        }}
    finally:
        final = hash_file(source)
        log.write(f"raw SHA-256 after {final}\n")
        if final != initial or (photo.exists() and hash_file(photo) != initial):
            raise RuntimeError("RAW changed during run")


def adapter_id(name):
    normalized = re.sub(r"[^a-z0-9]", "", name.casefold())
    normalized = normalized.removeprefix("nvidiacuda")
    return re.sub(r"(?:discretegpu|integratedgpu)(?:vulkan|dx12|metal)$", "", normalized)

def journal(mode, row):
    """Atomically keep a finished or blocked row in the checked-in result file."""
    report = ROOT / "docs/tasks/P8-44-result.md"
    section = "## Stage 2 run ledger"
    marker = "## Proposed STATUS row"
    doc = report.read_text(encoding="utf-8-sig")
    if section not in doc:
        doc = doc.replace(marker, section + "\n\n" + marker, 1)
    readable = {
        key: value for key, value in row.items()
        if key != "log"
    }
    encoded = json.dumps(readable, ensure_ascii=False).replace("\n", " ")
    log = Path(row["log"])
    note = f"- {mode} — {encoded}. Log file {log}.\n"
    if log.is_file():
        hashes = [line for line in log.read_text(encoding="utf-8").splitlines()
                  if line.lower().startswith("raw sha-256 ")]
        if hashes:
            note += "  " + ". ".join(dict.fromkeys(hashes)) + ".\n"
    updated = doc.replace(marker, note + "\n" + marker, 1)
    temporary = report.with_suffix(".md.tmp")
    temporary.write_text(updated, encoding="utf-8")
    os.replace(temporary, report)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["build", "proof", "sample", "gpu-proof", "gpu-sample", "develop-proof", "develop-sample", "develop-profile", "develop-round6", "develop-final"])
    parser.add_argument("cameras", nargs="*", choices=None, metavar="CAMERA")
    parser.add_argument("--cases")
    parser.add_argument("--minutes", type=float, default=90)
    parser.add_argument("--skip-4k-xt5", action="store_true")
    parser.add_argument("--resume-final", action="store_true", help="reuse completed Final rows")
    parser.add_argument("--resume-round6", action="store_true",
                        help="reuse completed round 6 rows and retry interruptions")
    parser.add_argument("--trace", action="store_true",
                        help="capture stage pixels during proof (native GPU and CPU Fit)")
    parser.add_argument("--backends", default="cpu,gpu")
    parser.add_argument("--windows", default="1080p,1440p,1440p-150,4k,4k-150")
    args = parser.parse_args()
    if args.resume_final and args.mode != "develop-final":
        parser.error("--resume-final requires develop-final")
    if args.resume_round6 and args.mode != "develop-round6":
        parser.error("--resume-round6 requires develop-round6")
    cameras = args.cameras or list(PHOTOS)
    if any(camera not in PHOTOS for camera in cameras):
        parser.error("camera must be one of " + ", ".join(PHOTOS))
    WORK.mkdir(parents=True, exist_ok=True)
    if args.mode == "build":
        build()
        return 0
    sources = {ORACLE: [HERE / "dt_demosaic.c", S4 / "install/bin/libdarktable.dll"],
               NATIVE: [HERE / "Cargo.toml", HERE / "Cargo.lock", HERE / "src/main.rs"]}
    if args.mode.startswith(("develop-", "gpu-")):
        sources[DEVELOP_LX] = [ROOT / "luminexis/crates/lx-pipe/examples/p844_develop.rs"]
    if args.mode.startswith("develop-"):
        sources[DEVELOP_DT] = [HERE / "dt_develop.c", HERE / "build_float_pipe.py", S4 / "install/bin/libdarktable.dll"]
    for binary, inputs in sources.items():
        if not binary.is_file() or any(source.stat().st_mtime_ns > binary.stat().st_mtime_ns
                                       for source in inputs):
            parser.error(f"{binary.name} is missing or stale. Run build first.")
    if args.mode.startswith("develop-"):
        if args.trace:
            if args.mode != "develop-proof":
                parser.error("--trace is only supported for develop-proof")
            os.environ["P844_STAGE_TRACE"] = "1"
        sys.dont_write_bytecode = True
        from develop_matrix import suite
        return suite(sys.modules[__name__], args, cameras)
    backend = "gpu" if args.mode.startswith("gpu-") else "cpu"
    mode = args.mode.removeprefix("gpu-")
    logs = Path(tempfile.mkdtemp(prefix=f"{args.mode}-", dir=WORK))
    failed = False
    for camera in cameras:
        result = {"status": "blocked"}
        with (logs / f"{camera}.log").open("w", encoding="utf-8") as log:
            try:
                for attempt in (1, 2):
                    with gate("bench"), tempfile.TemporaryDirectory(prefix=f"{camera}-", dir=WORK) as folder:
                        if mode == "sample":
                            log.write(f"pre-group CPU load {require_idle_cpu():.2%}\n")
                        result = series(camera, mode, Path(folder), log, backend)
                    if result["status"] != "noisy":
                        break
                    log.write(f"group {attempt} exceeded 15% min–max spread\n")
            except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
                log.write(f"blocked: {error}\n")
                result = {"status": "blocked", "reason": str(error)}
        failed |= result["status"] in ("blocked", "noisy")
        row = {"camera": camera, "metric": f"{backend.upper()} demosaic only", **result,
               "log": str(logs / f"{camera}.log")}
        journal(args.mode, row)
        print(json.dumps(row), flush=True)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())

