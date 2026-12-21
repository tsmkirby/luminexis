"""Compare synthetic CPU outputs with the shipped DLL, by float bit pattern."""
import argparse
import math
import os
from pathlib import Path
import random
import struct
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("darktable", type=Path)
parser.add_argument("work", type=Path)
parser.add_argument("rust", type=Path)
parser.add_argument("--strict", action="store_true", help="fail on any shipped pixel mismatch")
parser.add_argument("--case", help="run only the pixel cases whose label contains this text")
parser.add_argument("--gpu", type=Path, help="compare the full GPU operator with the CPU port")
parser.add_argument("--opencl", action="store_true", help="time the shipped OpenCL processing path")
args = parser.parse_args()
work = args.work.resolve()
install = args.darktable.resolve() / "install"
env = os.environ | {"PATH": str(install / "bin") + os.pathsep + os.environ["PATH"]}
oracle = [work / "capture.exe", install / "lib/darktable/plugins/libdenoiseprofile.dll"]
rust = [args.rust.resolve()]

def run(exe, params, source, output, width, height, workers=1, repeats=5, extra=()):
    return subprocess.check_output(
        [str(arg) for arg in [*exe, params, source, output, width, height, workers, repeats, *extra]],
        env=env | {"OMP_NUM_THREADS": str(workers), "OMP_DYNAMIC": "FALSE"},
        text=True, timeout=600,
    ).strip()

def compare(a, b, channel_step=1):
    mismatch = [0] * channel_step
    maximum = 0.0
    floats = iter(struct.iter_unpack("<f", a))
    expected = iter(struct.iter_unpack("<f", b))
    assert len(a) == len(b)
    for i, ((x,), (y,)) in enumerate(zip(floats, expected)):
        if a[i * 4:i * 4 + 4] != b[i * 4:i * 4 + 4]:
            mismatch[i % channel_step] += 1
            if math.isfinite(x) and math.isfinite(y):
                maximum = max(maximum, abs(x - y))
    return mismatch, maximum

def params_blob(mode, color, new_vst):
    return (
        struct.pack("<14fi", 1, 3, 1, 1, 0, 0, 0.1, 1,
                    0.0001, 0.0001, 0.0001, 0, 0, 0, mode)
        + struct.pack("<84f", *([i / 6 for i in range(7)] * 6), *([0.5] * 42))
        + struct.pack("<5i", 1, 1, new_vst, color, 1)
    )

def history_blob(version):
    old_x = [i / 4 for i in range(5)] * 4
    old_y = [i / 32 for i in range(20)]
    old_curves = struct.pack("<40f", *old_x, *old_y)
    scalars = [1.25]
    if version >= 5:
        scalars.append(4.5)
    scalars.append(2.5)
    if version >= 8:
        scalars.extend([0.8, -2])
    if version >= 6:
        scalars.append(0.25)
    if version >= 7:
        scalars.append(0.5)
    if version >= 8:
        scalars.append(2)
    scalars.extend([0.0001, 0.0002, 0.0003, 0, 1e-7, 2e-7])
    blob = struct.pack(f"<{len(scalars)}f", *scalars)
    if version >= 2:
        blob += struct.pack("<i", 4)
    if version >= 4:
        blob += old_curves
    if version >= 7:
        blob += struct.pack("<2i", 1, 0)
    if version == 8:
        blob += struct.pack("<i", 1)
    return blob

params = work / "params.bin"
actual = work / "actual.f32"
expected = work / "expected.f32"
history_cases = []
for version in range(1, 13):
    if version <= 8:
        history = history_blob(version)
    elif version == 9:
        # The shipped helper expects a padded intermediate for this version.
        history = params_blob(4, 1, 1)
    elif version <= 11:
        history = params_blob(4, 1, 1)[:412]
    else:
        history = params_blob(4, 1, 1)
    params.write_bytes(history.ljust(416, b"\0"))
    if version < 12:
        run(oracle, params, "legacy", expected, version, len(history))
    else:
        expected.write_bytes(history)
    run(rust, params, "legacy", actual, version, len(history))
    assert actual.read_bytes() == expected.read_bytes(), f"history version {version}"
    print(f"history v{version}: {actual.stat().st_size} bytes exact", flush=True)
    migrated = expected.read_bytes().ljust(416, b"\0")
    history_cases.append((f"v{version}", version, history, migrated))
    if version == 9:
        narrow = history[:172] + history[228:340] + history[396:408]
        assert len(narrow) == 296
        history_cases.append(("v9 narrow", version, narrow, migrated))

w, h = 129, 97
rng = random.Random(494)
source = work / "synthetic.f32"
source.write_bytes(b"".join(struct.pack("<4f",
    0.12 + 0.3 * (x > 46) + rng.uniform(-0.08, 0.08),
    0.14 + 0.3 * (x > 46) + rng.uniform(-0.06, 0.06),
    0.16 + 0.3 * (x > 46) + rng.uniform(-0.07, 0.07),
    float((x + y) % 19) / 18,
) for y in range(h) for x in range(w)))
mismatches = 0
gpu_failures = 0
cases = [(0, 0), (1, 0), (1, 1), (2, 1), (3, 0), (4, 0), (4, 1)]
case_matrix = [(f"mode={mode} color={color} vst={vst}", 12, blob, blob, (mode, color, vst))
               for mode, color in cases for vst in (0, 1)
               for blob in [params_blob(mode, color, vst)]]
case_matrix.extend((f"history {label} pixels", version, historical, migrated, None)
                   for label, version, historical, migrated in history_cases)
rust_params = work / "rust-params.bin"
for name, version, historical, migrated, mode_config in case_matrix:
    if args.case and args.case not in name:
        continue
    params.write_bytes(migrated)
    rust_params.write_bytes(historical)
    dt_ms = run(oracle, params, source, expected, w, h)
    oracle_one = expected.read_bytes()
    one = None
    for workers in (1, 8):
        lx_ms = run(rust, rust_params, source, actual, w, h, workers, extra=(version,))
        a = actual.read_bytes()
        diff, max_error = compare(a, oracle_one, 4)
        print(f"{name} workers={workers}: "
              f"mismatch={diff} max_finite={max_error:.9g} "
              f"dt_serial={dt_ms} lx={lx_ms}", flush=True)
        if workers == 1:
            one = a
        assert a == one, f"Rust changed bits between one and eight workers: {name}"
        mismatches += sum(diff)
    dt_ms = run(oracle, params, source, expected, w, h, 8)
    drift, max_error = compare(oracle_one, expected.read_bytes(), 4)
    print(f"{name}: darktable dt_thread_diff={drift} "
          f"max_finite={max_error:.9g} dt_workers_8={dt_ms}", flush=True)
    if args.gpu:
        gpu_output = work / "gpu.f32"
        gpu_ms = run([args.gpu.resolve()], rust_params, source, gpu_output, w, h, extra=(version,))
        gpu = gpu_output.read_bytes()
        assert len(gpu) == len(one)
        check = subprocess.run([str(rust[0]), "compare", str(actual), str(gpu_output)],
                               capture_output=True, text=True, check=False, timeout=600)
        print(f"{name}: GPU {check.stdout.strip()} gpu={gpu_ms}", flush=True)
        gpu_failures += check.returncode != 0
    if args.opencl and mode_config and mode_config[2] and mode_config[0] != 2:
        mode, color, vst = mode_config
        config = work / "cl-config"
        cache = work / "cl-cache"
        config.mkdir(exist_ok=True)
        cache.mkdir(exist_ok=True)
        cl_log = run(oracle, params, source, work / f"mode-{mode}-color-{color}-opencl.f32", w, h, 8, 20,
                     (install / "share/darktable", config, cache))
        print(f"mode={mode} color={color} vst={vst}: shipped OpenCL "
              f"{next(line for line in cl_log.splitlines() if line.strip().endswith(' ms'))}", flush=True)

if args.strict and mismatches:
    raise SystemExit(f"{mismatches} shipped pixel mismatches")


if gpu_failures:
    raise SystemExit(f"{gpu_failures} GPU cases outside the CPU gate")
