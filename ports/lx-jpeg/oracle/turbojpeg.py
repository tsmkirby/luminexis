"""Compare Rust TurboJPEG helpers and packed compression with the installed DLL."""
import argparse
import ctypes as c
import hashlib
from itertools import product
from pathlib import Path
import random
import struct

from compare import ROOT, WORK, fixture, invoke

DLL = Path("C:/msys64/ucrt64/bin/libturbojpeg.dll")
SHA256 = "ef0d307eded65e2057ddce4fd155227c1b38c73d3d0ab8348d1b488e7c03e00f"
RUST = ROOT / "target" / "release" / "examples" / "turbojpeg.exe"
CHANNELS = (3, 3, 4, 4, 4, 4, 1, 4, 4, 4, 4, 4)


def signature(dll, name, result, *args):
    function = getattr(dll, name)
    function.restype = result
    function.argtypes = args
    return function


def geometry(dll):
    class Factor(c.Structure):
        _fields_ = [("num", c.c_int), ("den", c.c_int)]

    scales = signature(dll, "tj3GetScalingFactors", c.POINTER(Factor), c.POINTER(c.c_int))
    count = c.c_int()
    factors = scales(c.byref(count))
    reference = [(factors[index].num, factors[index].den) for index in range(count.value)]
    got = invoke(RUST, "scales").stdout.decode().splitlines()
    assert reference == [tuple(map(int, line.split())) for line in got]

    jpeg = signature(dll, "tj3JPEGBufSize", c.c_size_t, *[c.c_int] * 3)
    yuv = signature(dll, "tj3YUVBufSize", c.c_size_t, *[c.c_int] * 4)
    plane = signature(dll, "tj3YUVPlaneSize", c.c_size_t, *[c.c_int] * 5)
    pw = signature(dll, "tj3YUVPlaneWidth", c.c_int, *[c.c_int] * 3)
    ph = signature(dll, "tj3YUVPlaneHeight", c.c_int, *[c.c_int] * 3)
    count = 0
    for sub, (width, height), (alignment, stride) in product(
        range(-1, 9), ((0, 7), (1, 1), (17, 33), (513, 47), (80000, 80000),
                       (2147483647, 1), (1, 2147483647)),
        ((1, 0), (4, 29), (8, -29), (3, 1), (128, -2147483648)),
    ):
        expected = [(jpeg(width, height, sub), yuv(width, alignment, height, sub))]
        expected.extend((pw(index, width, sub), ph(index, height, sub),
                         plane(index, width, stride, height, sub)) for index in range(4))
        actual = invoke(RUST, "sizes", sub, width, height, alignment, stride).stdout.decode()
        actual = [tuple(map(int, line.split())) for line in actual.splitlines()]
        assert actual == expected, (sub, width, height, alignment, stride, expected, actual)
        count += 14
    print(f"TurboJPEG buffer geometry: {count} comparisons and {len(reference)} scaling factors matched")


def compression(dll):
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    set_icc = signature(dll, "tj3SetICCProfile", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t)
    compress = {}
    for precision in (8, 12, 16):
        compress[precision] = signature(dll, f"tj3Compress{precision}", c.c_int, c.c_void_p,
                                        c.c_void_p, *[c.c_int] * 4,
                                        c.POINTER(c.c_void_p), c.POINTER(c.c_size_t))

    folder = WORK / "turbojpeg"
    folder.mkdir(exist_ok=True)
    source, output, icc = (folder / name for name in ("source.raw", "rust.jpg", "profile.icc"))
    count = 0
    packed = ((8, 0), (12, 0), (8, 1), (12, 1), (16, 1), (2, 1), (9, 1), (13, 1))
    for (precision, lossless), pixel_format, sub, flags in product(
        packed, range(12), range(9), (0, 3, 12, 25)
    ):
        # Lossless ignores subsampling and the lossy-only switches.
        if lossless and (sub != 0 or flags not in (0, 3)):
            continue
        if not lossless and ((pixel_format == 6 and sub != 3)
                            or (pixel_format == 11 and sub in (3, 7, 8))):
            continue
        width, height = (19, 13)
        pitch = width * CHANNELS[pixel_format] + (5 if flags & 1 else 0)
        rng = random.Random(0x4A504547)
        samples = [rng.randrange(1 << precision) for _ in range(pitch * height)]
        data = bytes(samples) if precision <= 8 else struct.pack(f"<{len(samples)}H", *samples)
        source.write_bytes(data)
        profile = bytes(range(255)) if flags else b""
        icc.write_bytes(profile)
        handle = init(0, 3002001)
        assert handle
        buf, length = c.c_void_p(), c.c_size_t()
        restart = 2 if flags else 0
        try:
            params = {1: flags & 1, 3: 89, 4: sub, 7: precision,
                      10: (flags >> 1) & 1, 11: (flags >> 2) & 1,
                      12: (flags >> 3) & 1, 14: (flags >> 4) & 1, 15: lossless, 19: restart}
            if lossless:
                params.update({16: 7, 17: 1})
            for key, value in params.items():
                assert set_param(handle, key, value) == 0, get_error(handle)
            assert set_icc(handle, profile or None, len(profile)) == 0, get_error(handle)
            build = compress[8 if precision <= 8 else 12 if precision <= 12 else 16]
            assert build(handle, data, width, pitch, height, pixel_format,
                         c.byref(buf), c.byref(length)) == 0, (packed, pixel_format, sub, flags, get_error(handle))
            expected = c.string_at(buf, length.value)
        finally:
            if buf:
                free(buf)
            destroy(handle)
        invoke(RUST, "compress", source, output, width, height, pitch, pixel_format, sub,
               precision, lossless, flags, restart, icc)
        actual = output.read_bytes()
        if actual != expected:
            first = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                         min(len(actual), len(expected)))
            raise AssertionError((precision, lossless, pixel_format, sub, flags, first,
                                  actual[first:first + 16].hex(), expected[first:first + 16].hex()))
        count += 1
    print(f"TurboJPEG packed compression: {count} byte-identical JPEGs")



def decompression(dll):
    class Factor(c.Structure):
        _fields_ = [("num", c.c_int), ("den", c.c_int)]

    class Region(c.Structure):
        _fields_ = [(name, c.c_int) for name in ("x", "y", "w", "h")]

    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_param = signature(dll, "tj3Get", c.c_int, c.c_void_p, c.c_int)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    get_icc = signature(dll, "tj3GetICCProfile", c.c_int, c.c_void_p,
                        c.POINTER(c.c_void_p), c.POINTER(c.c_size_t))
    header = signature(dll, "tj3DecompressHeader", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t)
    scale = signature(dll, "tj3SetScalingFactor", c.c_int, c.c_void_p, Factor)
    crop = signature(dll, "tj3SetCroppingRegion", c.c_int, c.c_void_p, Region)
    decompressors = {
        bits: signature(dll, f"tj3Decompress{bits}", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t,
                        c.c_void_p, c.c_int, c.c_int) for bits in (8, 12, 16)
    }
    folder = WORK / "turbojpeg"
    icc, source, output = (folder / name for name in ("decoded.icc", "decode.jpg", "decoded.raw"))
    count = headers = 0
    cases = [(bits, sampling, progressive, arithmetic, 0)
             for bits, sampling, progressive, arithmetic in product(
                 (8, 12), (11, 12, 21, 22, 41, 42, 24), (0, 1), (0, 1))]
    cases.extend((precision, 0, 0, 0, 7) for precision in (2, 8, 9, 12, 13, 16))
    for bits, sampling, progressive, arithmetic, predictor in cases:
        jpeg = fixture(f"tj-decode-{bits}-{sampling}-{progressive}-{arithmetic}-{predictor}",
                       width=41, height=35, precision=bits, sampling=sampling,
                       progressive=progressive, arithmetic=arithmetic, predictor=predictor,
                       point=int(bool(predictor)), restart=0).read_bytes()
        profile = bytes(range(250)) * 300
        chunks = [profile[i:i + 65000] for i in range(0, len(profile), 65000)]
        app = b"".join(b"\xff\xe2" + struct.pack(">H", len(chunk) + 16)
                       + b"ICC_PROFILE\0" + bytes((i + 1, len(chunks))) + chunk
                       for i, chunk in reversed(list(enumerate(chunks))))
        jpeg = jpeg[:2] + app + jpeg[2:]
        source.write_bytes(jpeg)
        handle = init(1, 3002001)
        assert handle
        try:
            assert header(handle, jpeg, len(jpeg)) == 0, get_error(handle)
            reference = [get_param(handle, p) for p in (5, 6, 7, 4, 8, 12, 14, 15, 16, 17, 20, 21, 22)]
            got = invoke(RUST, "header", source, icc).stdout.decode().split()
            assert list(map(int, got)) == reference, (bits, sampling, progressive, got, reference)
            buf, length = c.c_void_p(), c.c_size_t()
            assert get_icc(handle, c.byref(buf), c.byref(length)) == 0, get_error(handle)
            try:
                assert icc.read_bytes() == c.string_at(buf, length.value) == profile
            finally:
                free(buf)
            headers += 1
            variants = ((1, 1),) if predictor else ((1, 1), (3, 8), (13, 8))
            formats = (0, 8) if predictor else (0, 1, 6, 8)
            modes = (8,) if bits <= 8 else (12,) if bits <= 12 else (16,)
            if bits == 8 and not predictor:
                modes = (8, 12)
            for (num, den), depth, pixel_format, flags in product(variants, modes, formats, (0, 7)):
                assert scale(handle, Factor(num, den)) == 0, get_error(handle)
                width = (41 * num + den - 1) // den
                height = (35 * num + den - 1) // den
                x = y = crop_width = crop_height = 0
                if flags and not predictor:
                    mcu = (sampling // 10 * 8 * num + den - 1) // den
                    if mcu + 2 < width:
                        x, y = mcu, 1
                        crop_width, crop_height = width - x - 1, height - y - 1
                assert crop(handle, Region(x, y, crop_width, crop_height)) == 0, get_error(handle)
                for key, value in {1: flags & 1, 9: (flags >> 2) & 1, 10: (flags >> 1) & 1}.items():
                    assert set_param(handle, key, value) == 0, get_error(handle)
                actual_width, rows = crop_width or width, crop_height or height
                pitch = CHANNELS[pixel_format] * actual_width + 5
                buffer_size = pitch * rows * (1 if depth == 8 else 2)
                buffer = (c.c_ubyte * buffer_size)(*([0xa5] * buffer_size))
                assert decompressors[depth](handle, jpeg, len(jpeg), buffer, pitch, pixel_format) == 0, (
                    bits, sampling, progressive, arithmetic, depth, pixel_format, num, den, flags,
                    get_error(handle))
                invoke(RUST, "decompress", source, output, depth, pixel_format, pitch, rows,
                       num, den, x, y, crop_width, crop_height, flags)
                actual = output.read_bytes()
                expected = bytes(buffer)
                if actual != expected:
                    first = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                                 min(len(actual), len(expected)))
                    raise AssertionError((bits, sampling, progressive, arithmetic, depth, pixel_format,
                                          num, den, flags, first, actual[first:first + 16].hex(),
                                          expected[first:first + 16].hex()))
                count += 1
        finally:
            destroy(handle)
    print(f"TurboJPEG packed decompression: {count} byte-identical rasters, {headers} matching headers and ICC profiles")



def planar_compression(dll):
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    pw = signature(dll, "tj3YUVPlaneWidth", c.c_int, *[c.c_int] * 3)
    ph = signature(dll, "tj3YUVPlaneHeight", c.c_int, *[c.c_int] * 3)
    contiguous = signature(dll, "tj3CompressFromYUV8", c.c_int, c.c_void_p, c.c_void_p,
                           c.c_int, c.c_int, c.c_int, c.POINTER(c.c_void_p), c.POINTER(c.c_size_t))
    separate = signature(dll, "tj3CompressFromYUVPlanes8", c.c_int, c.c_void_p,
                         c.POINTER(c.c_void_p), c.c_int, c.POINTER(c.c_int),
                         c.c_int, c.POINTER(c.c_void_p), c.POINTER(c.c_size_t))
    folder = WORK / "turbojpeg"
    source, output = folder / "yuv.raw", folder / "yuv.jpg"
    count = 0
    for sub, (width, height), alignment, layout, flags in product(
        range(9), ((1, 1), (31, 35), (64, 65)), (1, 8), ("contiguous", "planes"), (0, 6, 8, 16)
    ):
        generator = random.Random(0x595556)
        strides = (c.c_int * 3)()
        offsets = [0, 0, 0]
        span = 0
        for i in range(1 if sub == 3 else 3):
            w, h = pw(i, width, sub), ph(i, height, sub)
            strides[i] = (w + alignment - 1) // alignment * alignment if layout == "contiguous" else w + alignment + i
            offsets[i] = span
            span += strides[i] * h
        data = generator.randbytes(span)
        source.write_bytes(data)
        handle = init(0, 3002001)
        assert handle
        buf, length = c.c_void_p(), c.c_size_t()
        try:
            for key, value in {3: 89, 4: sub, 10: (flags >> 1) & 1, 11: (flags >> 2) & 1,
                               12: (flags >> 3) & 1, 14: (flags >> 4) & 1}.items():
                assert set_param(handle, key, value) == 0, get_error(handle)
            if layout == "contiguous":
                result = contiguous(handle, data, width, alignment, height, c.byref(buf), c.byref(length))
            else:
                storage = c.create_string_buffer(data)
                address = c.addressof(storage)
                planes = (c.c_void_p * 3)(*[address + offsets[i] if strides[i] else None for i in range(3)])
                result = separate(handle, planes, width, strides, height, c.byref(buf), c.byref(length))
            assert result == 0, (sub, width, height, layout, flags, get_error(handle))
            expected = c.string_at(buf, length.value)
        finally:
            if buf:
                free(buf)
            destroy(handle)
        invoke(RUST, "yuv-compress", source, output, width, height, sub, alignment, flags, layout)
        assert output.read_bytes() == expected, (sub, width, height, alignment, layout, flags)
        count += 1
    print(f"TurboJPEG planar compression: {count} byte-identical JPEGs")



def planar_decompression(dll, edges=False):
    class Factor(c.Structure):
        _fields_ = [("num", c.c_int), ("den", c.c_int)]

    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    scale = signature(dll, "tj3SetScalingFactor", c.c_int, c.c_void_p, Factor)
    pw = signature(dll, "tj3YUVPlaneWidth", c.c_int, *[c.c_int] * 3)
    ph = signature(dll, "tj3YUVPlaneHeight", c.c_int, *[c.c_int] * 3)
    contiguous = signature(dll, "tj3DecompressToYUV8", c.c_int, c.c_void_p, c.c_void_p,
                           c.c_size_t, c.c_void_p, c.c_int)
    separate = signature(dll, "tj3DecompressToYUVPlanes8", c.c_int, c.c_void_p, c.c_void_p,
                         c.c_size_t, c.POINTER(c.c_void_p), c.POINTER(c.c_int))
    count = 0
    outside_blocks = 0
    output = WORK / "turbojpeg" / "decompressed.yuv"
    sampling = (11, 21, 22, 0, 12, 41, 14, 42, 24)
    sizes = ((1, 1), (7, 9), (16, 15), (33, 17)) if edges else ((41, 35), (64, 64))
    scales = ((2, 1), (15, 8), (7, 4), (13, 8), (3, 2), (11, 8), (5, 4), (9, 8),
              (1, 1), (7, 8), (3, 4), (5, 8), (1, 2), (3, 8), (1, 4), (1, 8)) if edges else (
                  (1, 1), (1, 2), (13, 8))
    for sub, (width, height), (num, den), alignment, layout, progressive in product(
        range(9), sizes, scales, (1, 8), ("contiguous", "planes"), (0, 1)
    ):
        path = fixture(f"tj-yuv-{sub}-{width}-{height}-{progressive}", width=width, height=height,
                       sampling=sampling[sub], input_color=1 if sub == 3 else 2,
                       progressive=progressive, arithmetic=progressive)
        jpeg = path.read_bytes()
        w = (width * num + den - 1) // den
        h = (height * num + den - 1) // den
        strides = (c.c_int * 3)()
        offsets = [0, 0, 0]
        span = 0
        beyond_blocks = False
        max_h, max_v = divmod(sampling[sub] or 11, 10)
        block = 8 * num // den
        for i in range(1 if sub == 3 else 3):
            cw, ch = pw(i, w, sub), ph(i, h, sub)
            h_samp, v_samp = (max_h, max_v) if i == 0 else (1, 1)
            blocks_w = (width * h_samp + 8 * max_h - 1) // (8 * max_h)
            blocks_h = (height * v_samp + 8 * max_v - 1) // (8 * max_v)
            beyond_blocks |= cw > blocks_w * block or ch > blocks_h * block
            strides[i] = (cw + alignment - 1) // alignment * alignment if layout == "contiguous" else cw + alignment + i
            offsets[i] = span
            span += strides[i] * ch
        storage = (c.c_ubyte * span)(*([0xa5] * span))
        handle = init(1, 3002001)
        assert handle
        try:
            assert scale(handle, Factor(num, den)) == 0, get_error(handle)
            assert set_param(handle, 9, progressive) == 0
            if layout == "contiguous":
                result = contiguous(handle, jpeg, len(jpeg), storage, alignment)
            else:
                address = c.addressof(storage)
                planes = (c.c_void_p * 3)(*[address + offsets[i] if strides[i] else None for i in range(3)])
                result = separate(handle, jpeg, len(jpeg), planes, strides)
            assert result == 0, (sub, width, height, num, den, alignment, layout, progressive, get_error(handle))
        finally:
            destroy(handle)
        if edges and beyond_blocks:
            # The DLL requests padding past a component's reconstructed blocks
            # here. The safe Rust API currently rejects this geometry.
            rejection = invoke(RUST, "yuv-decompress", path, output, alignment, num, den, layout, check=False)
            assert rejection.returncode != 0 and b"UnsupportedSampling" in rejection.stderr, rejection
            outside_blocks += 1
            continue
        invoke(RUST, "yuv-decompress", path, output, alignment, num, den, layout)
        actual = output.read_bytes()
        expected = bytes(storage)
        if actual != expected:
            first = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                         min(len(actual), len(expected)))
            raise AssertionError((sub, width, height, num, den, alignment, layout, progressive, first,
                                  actual[first:first + 16].hex(), expected[first:first + 16].hex()))
        count += 1
    print(f"TurboJPEG planar decompression: {count} byte-identical rasters")
    if edges:
        print(f"TurboJPEG planar scaled padding beyond component block bounds: {outside_blocks} differing outcomes")



def planar_conversion(dll):
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    pw = signature(dll, "tj3YUVPlaneWidth", c.c_int, *[c.c_int] * 3)
    ph = signature(dll, "tj3YUVPlaneHeight", c.c_int, *[c.c_int] * 3)
    encode = signature(dll, "tj3EncodeYUV8", c.c_int, c.c_void_p, c.c_void_p, *[c.c_int] * 4,
                       c.c_void_p, c.c_int)
    encode_planes = signature(dll, "tj3EncodeYUVPlanes8", c.c_int, c.c_void_p, c.c_void_p,
                              *[c.c_int] * 4, c.POINTER(c.c_void_p), c.POINTER(c.c_int))
    decode = signature(dll, "tj3DecodeYUV8", c.c_int, c.c_void_p, c.c_void_p, c.c_int,
                       c.c_void_p, *[c.c_int] * 4)
    decode_planes = signature(dll, "tj3DecodeYUVPlanes8", c.c_int, c.c_void_p,
                              c.POINTER(c.c_void_p), c.POINTER(c.c_int), c.c_void_p,
                              *[c.c_int] * 4)
    folder = WORK / "turbojpeg"
    source, output = folder / "conversion.input", folder / "conversion.output"
    count = 0
    for sub, (width, height), layout, bottom_up, color in product(
        range(9), ((1, 1), (17, 13), (64, 64)), ("contiguous", "planes"), (0, 1), (0, 1, 7, 10)
    ):
        rng = random.Random(0x575655)
        alignment = 8
        pitch = width * CHANNELS[color] + 7
        strides = (c.c_int * 3)()
        offsets = [0, 0, 0]
        span = 0
        for i in range(1 if sub == 3 else 3):
            w, h = pw(i, width, sub), ph(i, height, sub)
            strides[i] = (w + alignment - 1) // alignment * alignment if layout == "contiguous" else w + alignment + i
            offsets[i] = span
            span += strides[i] * h
        for command, mode in (("encode-yuv", 0), ("decode-yuv", 1)):
            handle = init(mode, 3002001)
            assert handle
            try:
                assert set_param(handle, 1, bottom_up) == 0
                assert set_param(handle, 4, sub) == 0
                if mode == 0:
                    packed = rng.randbytes(pitch * height)
                    data = (c.c_ubyte * span)(*([0xa5] * span))
                    address = c.addressof(data)
                    planes = (c.c_void_p * 3)(*[address + offsets[i] if strides[i] else None for i in range(3)])
                    if layout == "contiguous":
                        result = encode(handle, packed, width, pitch, height, color, data, alignment)
                    else:
                        result = encode_planes(handle, packed, width, pitch, height, color, planes, strides)
                    source.write_bytes(packed)
                    expected = bytes(data)
                else:
                    yuv = rng.randbytes(span)
                    data = c.create_string_buffer(yuv)
                    address = c.addressof(data)
                    planes = (c.c_void_p * 3)(*[address + offsets[i] if strides[i] else None for i in range(3)])
                    packed = (c.c_ubyte * (pitch * height))(*([0xa5] * (pitch * height)))
                    if layout == "contiguous":
                        result = decode(handle, data, alignment, packed, width, pitch, height, color)
                    else:
                        result = decode_planes(handle, planes, strides, packed, width, pitch, height, color)
                    source.write_bytes(yuv)
                    expected = bytes(packed)
                assert result == 0, (command, sub, width, height, layout, bottom_up, color, get_error(handle))
            finally:
                destroy(handle)
            invoke(RUST, command, source, output, width, height, color, pitch, sub, alignment,
                   layout, bottom_up)
            assert output.read_bytes() == expected, (command, sub, width, height, layout, bottom_up, color)
            count += 1
    print(f"TurboJPEG planar color conversion: {count} byte-identical buffers")


if __name__ == "__main__":
    assert hashlib.sha256(DLL.read_bytes()).hexdigest() == SHA256
    parser = argparse.ArgumentParser()
    parser.add_argument("--planar-edges", action="store_true")
    args = parser.parse_args()
    oracle = c.CDLL(str(DLL))
    if args.planar_edges:
        planar_decompression(oracle, edges=True)
        raise SystemExit
    geometry(oracle)
    compression(oracle)
    decompression(oracle)
    planar_compression(oracle)
    planar_decompression(oracle)
    planar_conversion(oracle)
