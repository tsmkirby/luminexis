"""Benchmark release ISLOW against the pinned libjpeg and TurboJPEG DLLs."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
import hashlib
import os
from pathlib import Path
from statistics import median
from time import perf_counter

from compare import DLL_SHA256, ORACLE, PIXELS, ROOT, WORK, fixture, invoke
from encode import ENCODE, RUST, source
from turbojpeg import DLL, SHA256, signature

TIMING = ROOT / "target" / "release" / "examples" / "timing.exe"
SIZES = ((257, 193, 400), (1537, 1025, 100), (3840, 2160, 20))


def turbo_times(dll, raw, width, height, jpeg, repeats):
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    setting = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    compress = signature(dll, "tj3Compress8", c.c_int, c.c_void_p, c.c_void_p,
                         *[c.c_int] * 4, c.POINTER(c.c_void_p), c.POINTER(c.c_size_t))
    decompress = signature(dll, "tj3Decompress8", c.c_int, c.c_void_p, c.c_void_p,
                           c.c_size_t, c.c_void_p, c.c_int, c.c_int)
    encoded, length = c.c_void_p(), c.c_size_t()
    decoded = c.create_string_buffer(width * height * 3)
    encoder, decoder = init(0, 3002001), init(1, 3002001)
    try:
        assert encoder and decoder
        # TJPARAM_QUALITY=3 and TJPARAM_SUBSAMP=4, TJSAMP_420=2.
        assert setting(encoder, 3, 85) == setting(encoder, 4, 2) == 0
        assert compress(encoder, raw, width, 0, height, 0, c.byref(encoded), c.byref(length)) == 0
        assert decompress(decoder, jpeg, len(jpeg), decoded, 0, 0) == 0
        encode_start = perf_counter()
        for _ in range(repeats):
            assert compress(encoder, raw, width, 0, height, 0, c.byref(encoded), c.byref(length)) == 0
        encode_ms = (perf_counter() - encode_start) * 1000 / repeats
        decode_start = perf_counter()
        for _ in range(repeats):
            assert decompress(decoder, jpeg, len(jpeg), decoded, 0, 0) == 0
        decode_ms = (perf_counter() - decode_start) * 1000 / repeats
        return encode_ms, decode_ms, c.string_at(encoded, length.value), decoded.raw
    finally:
        if encoded:
            free(encoded)
        destroy(encoder)
        destroy(decoder)


def time_ms(*args):
    return float(invoke(*args).stdout.split()[0])


def benchmark(dll, directory, width, height, repeats, trials, baseline):
    raw = source(width, height, 3, "noise", 8)
    jpeg = fixture(f"p488-speed-{width}x{height}", width=width, height=height,
                   quality=85, sampling=22)
    rust_output = directory / "rust.jpg"
    dll_output = directory / "dll.jpg"
    baseline_output = directory / "baseline.jpg"
    rust_pixels = directory / "rust.pixels"
    dll_pixels = directory / "dll.pixels"

    def encode_options(count):
        return (width, height, 2, 3, 85, 1, "-", 0, 0, 0, -1, 0, count, 0)

    invoke(ORACLE, "pixels", jpeg, dll_pixels, 0, 1, 1, 1, 2)
    invoke(PIXELS, jpeg, rust_pixels, 1, -1, 1, 0)
    reference_pixels = dll_pixels.read_bytes()
    assert rust_pixels.read_bytes() == reference_pixels
    def baseline_times():
        return (
            time_ms(baseline / "encode.exe", raw, baseline_output, *encode_options(repeats)),
            time_ms(baseline / "timing.exe", jpeg, repeats),
        )

    encode_times, decode_times = [], []
    for trial in range(trials):
        initial = baseline_times() if baseline and trial % 2 == 0 else None
        c_encode = time_ms(ORACLE, "encode", raw, dll_output, *encode_options(repeats))
        rust_encode = time_ms(RUST, raw, rust_output, *encode_options(repeats))
        expected = dll_output.read_bytes()
        assert rust_output.read_bytes() == expected
        c_decode = time_ms(ORACLE, "bench", jpeg, repeats)
        rust_decode = time_ms(TIMING, jpeg, repeats)
        tj_encode, tj_decode, tj_jpeg, tj_pixels = turbo_times(
            dll, raw.read_bytes(), width, height, jpeg.read_bytes(), repeats
        )
        assert tj_jpeg == expected
        assert tj_pixels == reference_pixels[8:]
        e = [rust_encode, c_encode, tj_encode]
        d = [rust_decode, c_decode, tj_decode]
        if baseline:
            baseline_encode, baseline_decode = initial or baseline_times()
            e.append(baseline_encode)
            d.append(baseline_decode)
            assert baseline_output.read_bytes() == expected
        encode_times.append(e)
        decode_times.append(d)
    for name, timings in (("encode", encode_times), ("decode", decode_times)):
        print(f"{width}x{height} {name}: " + " / ".join(f"{median(column):.3f}" for column in zip(*timings)),
              flush=True)

    return raw, jpeg, expected, reference_pixels


def check_workers(directory, width, height, fixture_data):
    raw, jpeg, expected, reference_pixels = fixture_data
    options = (width, height, 2, 3, 85, 1, "-", 0, 0, 0, -1, 0, 1, 0)

    def worker(index):
        output = directory / f"worker-{index}.jpg"
        pixels = directory / f"worker-{index}.pixels"
        invoke(RUST, raw, output, *options)
        invoke(PIXELS, jpeg, pixels, 1, -1, 1, 0)
        assert output.read_bytes() == expected and pixels.read_bytes() == reference_pixels

    with ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(worker, range(8)))
    print(f"Eight concurrent workers: {len(expected)} JPEG bytes and "
          f"{len(reference_pixels) - 8} RGB samples matched per worker.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--baseline", type=Path, help="directory with pre-change encode.exe and timing.exe")
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    for name in list(os.environ):
        if name.upper().startswith("JSIMD_") or name.upper() == "LX_JPEG_PROFILE":
            del os.environ[name]
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    assert hashlib.sha256(DLL.read_bytes()).hexdigest() == SHA256
    directory = WORK / "p488-speed"
    directory.mkdir(exist_ok=True)
    ENCODE.mkdir(exist_ok=True)
    dll = c.CDLL(str(DLL))
    print("Milliseconds per operation (Rust / JPEG 8 / TurboJPEG"
          + (" / pre-change Rust" if args.baseline else "") + ")", flush=True)
    worker_size = 1537, 1025
    for width, height, repeats in SIZES:
        fixture_data = benchmark(dll, directory, width, height, repeats, args.trials, args.baseline)
        if (width, height) == worker_size:
            worker_data = fixture_data
    check_workers(directory, *worker_size, worker_data)


if __name__ == "__main__":
    main()

