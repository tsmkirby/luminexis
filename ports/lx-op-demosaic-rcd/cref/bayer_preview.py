"""Capture synthetic Bayer previews from the shipped 5.6.2 DLL."""
import ctypes as c
import hashlib
import os
from pathlib import Path
import struct
import subprocess
from statistics import median
import sys
from time import perf_counter


ROOT = Path(__file__).resolve().parents[1]
INSTALL = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin")
WORK = ROOT / "target" / "bayer-preview"
PHASES = (0x94949494, 0x61616161, 0x49494949, 0x16161616)
CASES = ((63, 47, 31, 23, 0.5), (62, 48, 23, 18, 0.371),
         (113, 91, 15, 12, 0.137), (83, 77, 7, 6, 0.081))
BIN = Path("C:/msys64/ucrt64/bin")
SHIPPED = INSTALL.parent.parent / "build/lib/darktable/plugins/CMakeFiles/demosaic.dir/introspection_demosaic.c.obj"


def aligned_floats(count):
    raw = c.create_string_buffer(count * 4 + 63)
    offset = (-c.addressof(raw)) % 64
    return (c.c_float * count).from_buffer(raw, offset)


def digest(data):
    value = 0xcbf29ce484222325
    for (word,) in struct.iter_unpack("<I", data):
        value = ((value ^ word) * 0x100000001b3) & 0xffffffffffffffff
    return f"{value:016x}"


def build_demosaic_wrapper():
    assert hashlib.sha256(SHIPPED.read_bytes()).hexdigest() == (
        "8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0")
    obj = WORK / "bayer_full.obj"
    dll = WORK / "bayer_full.dll"
    subprocess.run([BIN / "objcopy.exe", "--globalize-symbol=demosaic_ppg",
                    "--globalize-symbol=vng_interpolate",
                    "--globalize-symbol=rcd_demosaic",
                    "--globalize-symbol=color_smoothing._omp_fn.0",
                    "--globalize-symbol=dual_demosaic._omp_fn.0",
                    "--globalize-symbol=dual_demosaic._omp_fn.1",
                    "--globalize-symbol=passthrough_monochrome._omp_fn.0",
                    "--globalize-symbol=passthrough_color._omp_fn.0", SHIPPED, obj],
                   check=True, timeout=120)
    temp = str(WORK / "gcc-tmp")
    Path(temp).mkdir(exist_ok=True)
    env = dict(os.environ, PATH=str(BIN) + ";" + os.environ["PATH"],
               TMP=temp, TEMP=temp, TMPDIR=temp)
    stubs = WORK / "shipped_stubs.c"
    stubs.write_text("\n".join(
        line for line in (ROOT / "cref/shipped_stubs.c").read_text().splitlines()
        if " dt_iop_image_copy(" not in line))
    subprocess.run([BIN / "gcc.exe", "-O2", "-shared", "-fopenmp", "-Wl,--allow-multiple-definition",
                    ROOT / "cref/bayer_full.c", stubs, obj, "-o", dll],
                   check=True, env=env, timeout=120)
    return c.CDLL(str(dll))


def capture_full(run, dual, omp):
    w, h = 119, 95
    src = aligned_floats(w * h)
    src[:] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
              for y in range(h) for x in range(w)]
    hashes = []
    for phase, filters in enumerate(PHASES):
        for case, (mode, threshold) in enumerate(((0, 0.0), (0, 0.25), (3, 0.0), (4, 0.0))):
            results = []
            for workers in (1, 8):
                omp.omp_set_num_threads(workers)
                out = aligned_floats(w * h * 4)
                run(out, src, w, h, filters, mode, threshold)
                results.append(bytes(out))
            assert results[0] == results[1], (filters, mode, threshold)
            (WORK / f"full-{phase}-{case}.f32").write_bytes(results[0])
            hashes.append(digest(results[0]))
    (WORK / "full-hashes.txt").write_text("\n".join(hashes) + "\n")
    print(f"{len(hashes)} shipped full-size cases, {len(hashes) * w * h * 4} lanes, identical at 1 and 8 workers")
    hashes.clear()
    for phase, filters in enumerate(PHASES):
        for case, mode in enumerate((2, -2)):
            results = []
            for workers in (1, 8):
                omp.omp_set_num_threads(workers)
                out = aligned_floats(w * h * 4)
                run(out, src, w, h, filters, mode, 0.0)
                results.append(bytes(out))
            assert results[0] == results[1], (filters, mode)
            (WORK / f"vng-{phase}-{case}.f32").write_bytes(results[0])
            hashes.append(digest(results[0]))
    (WORK / "vng-hashes.txt").write_text("\n".join(hashes) + "\n")
    print(f"{len(hashes)} shipped VNG4 cases, {len(hashes) * w * h * 4} lanes, identical at 1 and 8 workers")
    hashes.clear()
    for phase, filters in enumerate(PHASES):
        for case, (threshold, wb, show) in enumerate(((0.0, 0, 0), (0.2, 0, 0), (0.37, 1, 0), (0.0, 1, 1))):
            results = []
            for workers in (1, 8):
                omp.omp_set_num_threads(workers)
                out = aligned_floats(w * h * 4)
                dual(out, src, w, h, filters, threshold, wb, show)
                results.append(bytes(out))
            assert results[0] == results[1], (filters, threshold, wb, show)
            (WORK / f"dual-{phase}-{case}.f32").write_bytes(results[0])
            hashes.append(digest(results[0]))
    (WORK / "dual-hashes.txt").write_text("\n".join(hashes) + "\n")
    print(f"{len(hashes)} shipped RCD dual cases, {len(hashes) * w * h * 4} lanes, identical at 1 and 8 workers")


def benchmark(full, dual, half, mono, omp):
    w, h, ow, oh = 2048, 1536, 768, 576
    ri, ro = Roi(0, 0, w, h, 1), Roi(0, 0, ow, oh, 0.375)
    src = aligned_floats(w * h)
    out = aligned_floats(w * h * 4)
    src[:] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
              for y in range(h) for x in range(w)]
    omp.omp_set_num_threads(8)
    for name, fn, args in (
        ("PPG", full, (w, h, PHASES[0], 0, 0.0)),
        ("VNG4", full, (w, h, PHASES[0], 2, 0.0)),
        ("RCD dual", dual, (w, h, PHASES[0], 0.2, 0, 0)),
        ("Monochrome", full, (w, h, PHASES[0], 3, 0.0)),
        ("Photosite color", full, (w, h, PHASES[0], 4, 0.0)),
        ("Half-size", half, (c.byref(ro), c.byref(ri), ow, w, PHASES[0])),
        ("Preview mono", mono, (c.byref(ro), c.byref(ri), ow, w)),
    ):
        for _ in range(3):
            fn(out, src, *args)
        times = []
        for _ in range(11):
            start = perf_counter()
            fn(out, src, *args)
            times.append((perf_counter() - start) * 1000)
        print(f"darktable CPU {name}: {median(times):.3f} ms")


class Roi(c.Structure):
    _fields_ = [(name, c.c_int) for name in ("x", "y", "width", "height")] + [
        ("scale", c.c_float)]


def main():
    dll = INSTALL / "libdarktable.dll"
    assert hashlib.sha256(dll.read_bytes()).hexdigest() == (
        "ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456")
    WORK.mkdir(parents=True, exist_ok=True)
    with os.add_dll_directory(str(INSTALL)), os.add_dll_directory("C:/msys64/ucrt64/bin"):
        dt = c.CDLL(str(dll))
        omp = c.CDLL("libgomp-1.dll")
        wrapper = build_demosaic_wrapper()
        full, dual = wrapper.bayer_full, wrapper.bayer_dual
    half = dt.dt_iop_clip_and_zoom_demosaic_half_size_f
    mono = dt.dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f
    args = [c.POINTER(c.c_float)] * 2 + [c.POINTER(Roi)] * 2 + [c.c_int] * 2
    half.argtypes, mono.argtypes = args + [c.c_uint32], args
    full.argtypes = args[:2] + [c.c_int, c.c_int, c.c_uint32, c.c_int, c.c_float]
    dual.argtypes = args[:2] + [c.c_int, c.c_int, c.c_uint32, c.c_float, c.c_int, c.c_int]
    half.restype = mono.restype = full.restype = dual.restype = None
    capture_full(full, dual, omp)
    hashes = []
    lanes = 0
    for case, (w, h, ow, oh, scale) in enumerate(CASES):
        src = (c.c_float * (w * h))(*(
            ((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
            for y in range(h) for x in range(w)))
        ri, ro = Roi(2, 4, w, h, 1), Roi(1, 3, ow, oh, scale)
        for phase, filters in enumerate(PHASES):
            for name, fn, extra in [("half", half, (filters,)), ("mono", mono, ())]:
                result = []
                for workers in (1, 8):
                    omp.omp_set_num_threads(workers)
                    out = (c.c_float * (ow * oh * 4))()
                    fn(out, src, c.byref(ro), c.byref(ri), ow, w, *extra)
                    result.append(bytes(out))
                assert result[0] == result[1], (case, phase, name)
                (WORK / f"{case}-{phase}-{name}.f32").write_bytes(result[0])
                hashes.append(digest(result[0]))
                lanes += len(result[0]) // 4
    (WORK / "hashes.txt").write_text("\n".join(hashes) + "\n")
    print(f"{len(hashes)} shipped previews, {lanes} f32 lanes, identical at 1 and 8 workers")
    if "--bench" in sys.argv:
        benchmark(full, dual, half, mono, omp)


if __name__ == "__main__":
    main()
