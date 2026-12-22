"""Capture exact module output from the installed s4 darktable plugins."""
import argparse
from array import array
import ctypes as c
import hashlib
import os
from pathlib import Path
import struct
from statistics import median
import time

class Frame(c.Structure):
    _fields_ = [
        (name, c.c_int) for name in (
            "pipe_type late_scaling mask_display focus derive_profiles derive_roi use_opencl w h x y"
        ).split()
    ] + [("scale", c.c_float), ("iscale", c.c_float)] + [
        (name, c.c_int) for name in (
            "buf_w buf_h in_channels in_cst work_profile out_profile icc_type"
        ).split()
    ] + [("icc_filename", c.c_char_p)] + [
        (name, c.c_int) for name in (
            "icc_intent cache_entries salt_slot img_w img_h stored_orientation ri_set ri_x ri_y ri_w ri_h"
        ).split()
    ] + [("ri_scale", c.c_float)]

def benchmark_input(operation, width, height):
    # Generate exactly representable floats, using a small periodic input so
    # photo-sized runs need no original, fixture dump or large Python list.
    for y in range(min(64, height)):
        row = array("f")
        for x in range(64):
            detail = (x * y) % 13
            if operation == "hazeremoval":
                row.extend(((16 + x + detail) / 128, (12 + y + x % 7) / 128,
                            (18 + (x + y) % 31) / 128, 0))
            else:
                row.extend((12 + x / 2 + y / 8 + detail / 4, x / 4 - 4, y / 4 - 6, 0))
        copies, remainder = divmod(width, 64)
        yield row * copies + row[:remainder * 4]


def benchmark_params(operation):
    if operation == "atrous":
        x = [i / 5 for i in range(6)] * 5
        y = [0.5, 0.604, 0.66, 0.5, 0.5, 0.5] + [0.5] * 12 + [0.0] * 12
        return struct.pack("<i61f", 3, *(x + y + [1.0]))
    if operation == "bilat":
        return struct.pack("<i4f", 1, 0.5, 0.5, 0.6, 0.35)
    return struct.pack("<ffii", 0.64, 0.5, 0, 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("main", type=Path, help="workspace with the installed s4 build and p448 harness")
    parser.add_argument("output", type=Path, help="ignored oracle directory")
    parser.add_argument("--opencl", action="store_true")
    parser.add_argument("--bench-size", choices=("fit", "full"), help="time a photo-sized synthetic frame without writing dumps")
    parser.add_argument("--module", choices=("atrous", "bilat", "hazeremoval"), help="select one photo-sized benchmark")

    parser.add_argument("--case", help="capture a single named case")
    parser.add_argument("--repeats", type=int, default=1, help="warm up and report a median when greater than one")
    parser.add_argument("--bridge", type=Path, help="separate p434 oracle DLL with pipe iscale set")
    args = parser.parse_args()
    if args.bench_size and not args.module:
        parser.error("--bench-size requires --module")
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    install = args.main / "spikes/s4_dt_build/install"
    harness = args.main / "tools/module_oracle"
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    host = harness / "work/p448_host.dng"
    host_hash = hashlib.sha256(host.read_bytes()).hexdigest()
    directories = [os.add_dll_directory(str(p)) for p in (
        harness / "bin", install / "bin", Path("C:/msys64/ucrt64/bin")
    )]
    env_path = os.pathsep.join(str(p) for p in (install / "bin", Path("C:/msys64/ucrt64/bin")))
    os.environ["PATH"] = env_path + os.pathsep + os.environ["PATH"]
    dll = c.CDLL(str(args.bridge or harness / "bin/dtbridge.dll"))
    omp = c.CDLL(str(install / "bin/libgomp-1.dll"))
    omp.omp_set_num_threads.argtypes = [c.c_int]
    dll.dtb_init_ex.argtypes = [c.c_char_p] * 3 + [c.c_int]
    dll.dtb_last_error.restype = c.c_char_p
    dll.dtb_set_params_blob.argtypes = [c.c_int, c.c_char_p, c.c_char_p, c.c_int]
    dll.dtb_p434_process.argtypes = [
        c.c_int, c.c_char_p, c.POINTER(Frame), c.c_void_p, c.c_size_t,
        c.POINTER(c.c_float), c.c_void_p, c.c_size_t, c.POINTER(c.c_float), c.c_int,
    ]

    def checked(result):
        if result < 0:
            raise RuntimeError(dll.dtb_last_error())
        return result

    try:
        checked(dll.dtb_init_ex(
            os.fsencode(install / "share/darktable"), os.fsencode(output / "cfg"),
            os.fsencode(output / "cache"), int(args.opencl),
        ))
        image = checked(dll.dtb_load(os.fsencode(host)))
        cases = [
            ("atrous", "curves", 67, 53, 1.0, 1.0, 257, 191),
            ("atrous", "fit", 49, 33, 0.25, 1.0, 257, 191),
            ("atrous", "tiny", 5, 3, 1.0, 1.0, 5, 3),
            ("hazeremoval", "adaptive", 67, 53, 0.25, 1.0, 257, 191),
            ("hazeremoval", "legacy", 67, 53, 0.25, 1.0, 257, 191),
            ("hazeremoval", "tiles", 529, 41, 1.0, 1.0, 529, 41),
        ]
        if args.bench_size:
            fw, fh = 6016, 4016
            w, h = (1169, 782) if args.bench_size == "fit" else (fw, fh)
            cases = [(args.module, args.bench_size, w, h, w / fw, 1.0, fw, fh)]
        for operation, case, w, h, scale, iscale, fw, fh in cases:
            if args.case and case != args.case:
                continue
            module = operation.encode()
            print(f"Preparing {operation} {case}", flush=True)
            checked(dll.dtb_add_module(image, module))
            if args.bench_size:
                params = benchmark_params(operation)
            elif operation == "atrous":
                x = [0.0, 0.15, 0.37, 0.56, 0.83, 1.0] * 5
                y = [0.3, 0.55, 0.69, 0.57, 0.5, 0.49] * 3 + [0.01, 0.03, 0.07, 0.03, 0.01, 0.0] * 2
                params = struct.pack("<i61f", 3, *(x + y + [0.85]))
                values = [
                    v for j in range(h) for i in range(w)
                    for v in (12 + i / 2 + j / 8 + (i * j % 13) / 4, i / 3 - 4, j / 5 - 6, (i % 11) / 13)
                ]
            else:
                params = struct.pack("<ffii", -0.65 if case == "legacy" else 0.74, 0.53, case == "legacy", case != "legacy")
                values = [
                    v for j in range(h) for i in range(w) for v in (
                        0.15 + (i % 53) / 110 + (i * j % 13) / 260,
                        0.11 + j / 150 + (i % 7) / 30,
                        0.14 + ((i + j) % 31) / 54,
                        (i % 11) / 13,
                    )
                ]
            checked(dll.dtb_set_params_blob(image, module, params, len(params)))
            rgb = operation == "hazeremoval"
            cfg = Frame(
                pipe_type=-1, late_scaling=1, w=w, h=h, scale=scale, iscale=iscale,
                buf_w=fw, buf_h=fh, in_channels=4, in_cst=2 if rgb else 1,
                work_profile=-1, out_profile=-1, icc_type=-1, salt_slot=-1,
                stored_orientation=-9999, ri_scale=1, use_opencl=int(args.opencl),
            )
            size = w * h * 4 * c.sizeof(c.c_float)
            source_buffer = c.create_string_buffer(size + 63)
            dest_buffer = c.create_string_buffer(size + 63)
            source = (c.c_float * (w * h * 4)).from_address((c.addressof(source_buffer) + 63) & ~63)
            dest = (c.c_float * (w * h * 4)).from_address((c.addressof(dest_buffer) + 63) & ~63)
            if args.bench_size:
                for y, row in enumerate(benchmark_input(operation, w, h)):
                    row_data = row.tobytes()
                    for yy in range(y, h, 64):
                        c.memmove(c.addressof(source) + yy * w * 16, row_data, len(row_data))
            else:
                source[:] = values
            info = (c.c_float * 24)()
            stem = output / f"{operation}-{case}"
            if not args.bench_size:
                stem.with_suffix(".params").write_bytes(params)
                stem.with_suffix(".in.f32").write_bytes(bytes(source))
            for threads in ([1] if args.opencl or args.bench_size else [1, 8]):
                checked(dll.dtb_threads(threads))
                omp.omp_set_num_threads(threads)
                def run():
                    checked(dll.dtb_p434_process(image, module, c.byref(cfg), source, c.sizeof(source),
                                                 dest, None, c.sizeof(dest), info, len(info)))

                if args.repeats > 1:
                    run()
                times = []
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    run()
                    times.append(1000 * (time.perf_counter() - start))
                suffix = "opencl" if args.opencl else str(threads)
                if not args.bench_size:
                    stem.with_suffix(f".{suffix}.f32").write_bytes(bytes(dest))
                print(f"{stem.name} {suffix} {median(times):.3f} ms", flush=True)
    finally:
        assert hashlib.sha256(host.read_bytes()).hexdigest() == host_hash
        print(f"Immutable synthetic DNG SHA-256 {host_hash}", flush=True)

if __name__ == "__main__":
    main()
