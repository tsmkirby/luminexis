"""Compare transform sizing, JPEG outputs and custom filter calls."""
import ctypes as c
import hashlib
from itertools import product
import os
import struct

from compare import ROOT, WORK, fixture, invoke
from decoder_hooks import segment
from transform import exif
from turbojpeg import DLL, SHA256, signature


class Region(c.Structure):
    _fields_ = [(name, c.c_int) for name in ("x", "y", "w", "h")]


class Request(c.Structure):
    pass


Filter = c.CFUNCTYPE(c.c_int, c.POINTER(c.c_short), Region, Region, c.c_int, c.c_int,
                     c.POINTER(Request))
Request._fields_ = [("r", Region), ("op", c.c_int), ("options", c.c_int),
                    ("data", c.c_void_p), ("filter", Filter)]


def reference(dll, jpeg, profile, markers, restart, specs):
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    set_icc = signature(dll, "tj3SetICCProfile", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    header = signature(dll, "tj3DecompressHeader", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t)
    size = signature(dll, "tj3TransformBufSize", c.c_size_t, c.c_void_p, c.POINTER(Request))
    transform = signature(dll, "tj3Transform", c.c_int, c.c_void_p, c.c_void_p, c.c_size_t,
                          c.c_int, c.POINTER(c.c_void_p), c.POINTER(c.c_size_t), c.POINTER(Request))
    handle = init(2, 3002001)
    assert handle
    n = len(specs)
    buffers, sizes = (c.c_void_p * n)(), (c.c_size_t * n)()
    events = []

    @Filter
    def callback(coeffs, array, plane, component, index, _):
        events.extend((array.y, array.w, plane.h, component, index))
        checksum = 0
        for offset in range(array.w * 8):
            checksum = (checksum * 31 + coeffs[offset]) & 0xffffffff
        events.append(checksum)
        for x in range(array.w // 8):
            coeffs[x * 64] += 1 + component + index
            coeffs[x * 64 + 1] = (x % 7) - 3
        return 0

    requests = (Request * n)(*[Request(Region(x, y, w, h), op, flags, None,
                                       callback if use_filter else Filter())
                               for op, flags, x, y, w, h, use_filter in specs])
    try:
        assert set_param(handle, 25, markers) == 0, get_error(handle)
        assert set_param(handle, 19, restart) == 0, get_error(handle)
        assert set_icc(handle, profile or None, len(profile)) == 0, get_error(handle)
        assert header(handle, jpeg, len(jpeg)) == 0, get_error(handle)
        limits = [size(handle, c.byref(req)) for req in requests]
        # Header inspection updates these persistent parameters. Match the
        # Rust call's explicit default settings before invoking the transform.
        assert set_param(handle, 12, 0) == 0, get_error(handle)
        assert set_param(handle, 14, 0) == 0, get_error(handle)
        status = transform(handle, jpeg, len(jpeg), n, buffers, sizes, requests)
        images = [c.string_at(p, nbytes) if p else b"" for p, nbytes in zip(buffers, sizes)]
        return status, get_error(handle), limits, events, images
    finally:
        for buf in buffers:
            if buf:
                free(buf)
        destroy(handle)


def verify(dll, folder, jpeg, profile, markers, restart, specs):
    input_path, profile_path, output = (folder / name for name in ("input.jpg", "test.icc", "rust.bin"))
    input_path.write_bytes(jpeg)
    profile_path.write_bytes(profile)
    status, error, limits, events, images = reference(dll, jpeg, profile, markers, restart, specs)
    exe = ROOT / "target/release/examples/turbo_transform.exe"
    options = [",".join(map(str, spec)) for spec in specs]
    run = invoke(exe, input_path, output, profile_path, markers, restart, *options, check=False)
    if status != 0:
        assert run.returncode != 0, (specs, error, run.stdout, run.stderr)
        return 0
    assert not run.returncode, (specs, error, run.stderr)
    data = output.read_bytes()
    expected = struct.pack(f"<{len(limits)}I", *limits)
    assert data.startswith(expected), (specs, limits, struct.unpack_from(f"<{len(limits)}I", data))
    expected += struct.pack(f"<{len(events)+1}I", len(events), *events)
    assert data.startswith(expected), (specs, events, data[len(limits)*4:len(expected)].hex())
    offset = len(expected)
    for image in images:
        length, = struct.unpack_from("<I", data, offset)
        actual = data[offset+4:offset+4+length]
        if actual != image:
            (folder / "dll.jpg").write_bytes(image)
            (folder / "port.jpg").write_bytes(actual)
            raise AssertionError((specs, markers, restart, len(actual), len(image)))
        offset += 4 + length
    assert offset == len(data)
    return len(images)


def main():
    assert hashlib.sha256(DLL.read_bytes()).hexdigest() == SHA256
    os.add_dll_directory(str(DLL.parent))
    dll = c.CDLL(str(DLL))
    folder = WORK / "turbo-transform"
    folder.mkdir(exist_ok=True)
    count = rejected = 0
    for precision, sampling, progressive in product((8, 12), (11, 12, 21, 22, 41), (0, 1)):
        path = fixture(f"turbo-transform-{precision}-{sampling}-{progressive}",
                       width=39, height=29, precision=precision, sampling=sampling, progressive=progressive)
        data = path.read_bytes()
        jpeg = (data[:2] + segment(0xe3, b"APP3 metadata") +
                segment(0xe2, b"ICC_PROFILE\0\1\1source") + segment(0xfe, b"comment") + data[2:])
        for op, (flags, use_filter) in product(range(8), ((0, 1), (2, 1), (32, 0), (128, 0))):
            count += verify(dll, folder, jpeg, b"", 2, 2, [(op, flags, 0, 0, 0, 0, use_filter)])
        for copy in range(5):
            batch = [(0, 16, 0, 0, 0, 0, 1), (1, 64, 0, 0, 0, 0, 1),
                     (5, 4 | 256, 0, 0, 19, 17, 1), (0, 8, 0, 0, 0, 0, 0)]
            count += verify(dll, folder, jpeg, b"replacement", copy, 0, batch)
        exif_jpeg = jpeg[:2] + segment(0xe1, exif("<")) + jpeg[2:]
        batch = [(5, 4, 0, 0, 17, 13, 0), (0, 64, 0, 0, 0, 0, 0),
                 (0, 0, 0, 0, 0, 0, 0)]
        count += verify(dll, folder, exif_jpeg, b"", 2, 0, batch)
        for flags, x in ((4, 1), (1, 0)):
            assert verify(dll, folder, jpeg, b"", 2, 0, [(6, flags, x, 0, 0, 0, 0)]) == 0
            rejected += 1
    print(f"TurboJPEG transforms matched: {count} results, {rejected} rejected cases")


if __name__ == "__main__":
    main()
