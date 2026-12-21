"""Capture a read-only p471 CFA dump with the shipped single-worker AMaZE."""
import ctypes as c
import hashlib
import mmap
import os
from pathlib import Path
import struct
import sys
from time import perf_counter

from bayer_preview import BIN, INSTALL, WORK, aligned_floats, build_demosaic_wrapper


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main(source, mode="amaze"):
    source = Path(source)
    threshold, wb, mask = {"amaze": (0.0, 0, 0), "amaze-dual": (0.2, 1, 0),
                           "amaze-mask": (0.0, 1, 1)}[mode]
    before = sha256(source)
    WORK.mkdir(parents=True, exist_ok=True)
    path = WORK / f"{source.stem}-{mode}.f32"
    try:
        with source.open("rb") as stream:
            w, h, filters = struct.unpack("<III", stream.read(12))
            assert source.stat().st_size == 12 + w * h * 4
            filters &= ~(filters & (filters << 1) & 0xaaaaaaaa)
            src = aligned_floats(w * h)
            assert stream.readinto(src) == w * h * 4
        with os.add_dll_directory(str(INSTALL)), os.add_dll_directory(str(BIN)):
            if wb:
                dll = INSTALL / "libdarktable.dll"
                assert sha256(dll) == "ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456"
                c.CDLL(str(dll))
            omp = c.CDLL("libgomp-1.dll")
            wrapper = build_demosaic_wrapper()
        omp.omp_set_num_threads(1)
        run = wrapper.bayer_amaze_dual
        run.argtypes = [c.POINTER(c.c_float)] * 2 + [
            c.c_int, c.c_int, c.c_uint32, c.c_float, c.c_float, c.c_int, c.c_int]
        run.restype = None
        with path.open("w+b") as stream:
            stream.truncate(w * h * 16)
            with mmap.mmap(stream.fileno(), 0) as mapped:
                out = (c.c_float * (w * h * 4)).from_buffer(mapped)
                start = perf_counter()
                run(out, src, w, h, filters, 1.0, threshold, wb, mask)
                print(f"{w}x{h} {filters:08x}: {(perf_counter() - start) * 1000:.3f} ms")
                del out
        print(path)
    finally:
        assert sha256(source) == before
        print(f"{source.name} SHA-256 unchanged: {before}")


if __name__ == "__main__":
    main(*sys.argv[1:])
