"""Compare native Windows export ICC bytes against the LittleCMS DLL."""

import argparse
import ctypes as c
from pathlib import Path
import statistics
from time import perf_counter_ns


class XyY(c.Structure):
    _fields_ = [(name, c.c_double) for name in ("x", "y", "Y")]


class Primaries(c.Structure):
    _fields_ = [(name, XyY) for name in ("r", "g", "b")]


def oracle(library):
    dll = c.CDLL(str(library.resolve()))
    ptr = c.c_void_p
    u32 = c.c_uint32

    def bind(name, result, *args):
        function = getattr(dll, name)
        function.restype = result
        function.argtypes = args
        return function

    print("LittleCMS version:", bind("cmsGetEncodedCMMversion", c.c_int)())
    create = bind("cmsCreateRGBProfile", ptr, c.POINTER(XyY), c.POINTER(Primaries), c.POINTER(ptr))
    gamma = bind("cmsBuildGamma", ptr, ptr, c.c_double)
    parametric = bind("cmsBuildParametricToneCurve", ptr, ptr, c.c_int, c.POINTER(c.c_double))
    free_curve = bind("cmsFreeToneCurve", None, ptr)
    version = bind("cmsSetProfileVersion", None, ptr, c.c_double)
    flags = bind("cmsSetHeaderFlags", None, ptr, u32)
    alloc = bind("cmsMLUalloc", ptr, ptr, u32)
    set_ascii = bind("cmsMLUsetASCII", c.c_int, ptr, c.c_char_p, c.c_char_p, c.c_char_p)
    write = bind("cmsWriteTag", c.c_int, ptr, u32, ptr)
    free = bind("cmsMLUfree", None, ptr)
    save = bind("cmsSaveProfileToMem", c.c_int, ptr, ptr, c.POINTER(u32))
    close = bind("cmsCloseProfile", c.c_int, ptr)

    def profile(description, model, white, primaries, exponent):
        if exponent is None:
            parameters = (c.c_double * 5)(2.4, 1 / 1.055, 0.055 / 1.055, 1 / 12.92, 0.04045)
            curve = parametric(None, 4, parameters)
        else:
            curve = gamma(None, exponent)
        handle = create(XyY(*white, 1), Primaries(*(XyY(*xy, 1) for xy in primaries)), (ptr * 3)(*[curve] * 3))
        free_curve(curve)
        try:
            version(handle, 2.4)
            flags(handle, 1)
            for tag, string in [(b"cprt", "Public Domain"), (b"desc", description), (b"dmdd", model), (b"dmnd", "darktable")]:
                text = alloc(None, 1)
                try:
                    assert set_ascii(text, b"en", b"US", string.encode("ascii"))
                    assert write(handle, int.from_bytes(tag, "big"), text)
                finally:
                    free(text)
            size = u32()
            assert save(handle, None, c.byref(size))
            output = c.create_string_buffer(size.value)
            assert save(handle, output, c.byref(size))
            return output.raw
        finally:
            close(handle)

    return profile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dll", type=Path)
    parser.add_argument("rust_profiles", type=Path)
    args = parser.parse_args()
    build = oracle(args.dll)
    d65 = (0.31271, 0.32902)
    d50 = (0.34567, 0.35850)
    profiles = [
        ("srgb", "sRGB", "sRGB", d65, [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)], None),
        ("adobe", "Adobe RGB (compatible)", "Adobe RGB", d65, [(0.64, 0.33), (0.21, 0.71), (0.15, 0.06)], 2.19921875),
        ("rec2020", "Linear Rec2020 RGB", "Linear Rec2020 RGB", d65, [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)], 1.0),
        ("p3", "Display P3 RGB", "Display P3 RGB", d65, [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)], None),
        ("prophoto", "Linear ProPhoto RGB", "Linear ProPhoto RGB", d50, [(0.734699, 0.265301), (0.159597, 0.840403), (0.036598, 0.000105)], 1.0),
    ]
    failures = 0
    for name, *recipe in profiles:
        actual = (args.rust_profiles / f"{name}.icc").read_bytes()
        samples = []
        for _ in range(101):
            start = perf_counter_ns()
            expected = build(*recipe)
            samples.append(perf_counter_ns() - start)
        # The DLL and Rust profile must be compared with the same creation time.
        expected = expected[:24] + actual[24:36] + expected[36:]
        differences = [index for index, (a, b) in enumerate(zip(actual, expected)) if a != b]
        matches = actual == expected
        failures += not matches
        print(f"{name}: {len(actual)}/{len(expected)} bytes, {len(differences)} differing bytes, "
              f"first offsets {differences[:12]}, DLL median {statistics.median(samples) / 1000:.1f} us")
    return failures


if __name__ == "__main__":
    raise SystemExit(main())
