"""Compare persistent TurboJPEG state, abbreviated input, and repeated operations."""
import ctypes as c
import hashlib
import json
import subprocess

from turbojpeg import DLL, SHA256, WORK, ROOT, signature


class Factor(c.Structure):
    _fields_ = [("num", c.c_int), ("den", c.c_int)]


class Region(c.Structure):
    _fields_ = [(name, c.c_int) for name in ("x", "y", "w", "h")]


def abbreviated(jpeg):
    assert jpeg[:2] == b"\xff\xd8"
    tables = image = jpeg[:2]
    offset = 2
    while jpeg[offset:offset + 2] != b"\xff\xda":
        length = int.from_bytes(jpeg[offset + 2:offset + 4], "big") + 2
        marker = jpeg[offset:offset + length]
        if marker[1] in (0xdb, 0xc4):
            tables += marker
        else:
            image += marker
        offset += length
    return tables + b"\xff\xd9", image + jpeg[offset:]


def main():
    assert hashlib.sha256(DLL.read_bytes()).hexdigest() == SHA256
    dll = c.CDLL(str(DLL))
    i, h, s = c.c_int, c.c_void_p, c.c_size_t
    init = signature(dll, "tj3InitVersion", h, i, i)
    destroy = signature(dll, "tj3Destroy", i, h)
    set_param = signature(dll, "tj3Set", i, h, i, i)
    get_param = signature(dll, "tj3Get", i, h, i)
    error = signature(dll, "tj3GetErrorStr", c.c_char_p, h)
    code = signature(dll, "tj3GetErrorCode", i, h)
    scale = signature(dll, "tj3SetScalingFactor", i, h, Factor)
    crop = signature(dll, "tj3SetCroppingRegion", i, h, Region)
    header = signature(dll, "tj3DecompressHeader", i, h, h, s)
    compress = signature(dll, "tj3Compress8", i, h, h, i, i, i, i, c.POINTER(h), c.POINTER(s))
    decompress = signature(dll, "tj3Decompress8", i, h, h, s, h, i, i)
    alloc = signature(dll, "tj3Alloc", h, s)
    get_icc = signature(dll, "tj3GetICCProfile", i, h, c.POINTER(h), c.POINTER(s))
    free = signature(dll, "tj3Free", None, h)
    rust = ROOT / "target/release/examples/turbo_handle.exe"
    folder = WORK / "turbo-handle"
    folder.mkdir(exist_ok=True)
    width, height = 35, 27
    samples = bytes((13 * index + index // 11) % 256 for index in range(width * height * 3))
    (folder / "samples.raw").write_bytes(samples)
    (folder / "bad.jpg").write_bytes(b"bad")
    reference = {}
    count = 0

    for mode, version in ((0, 3002001), (1, 3002001), (2, 3001000), (2, 3002001)):
        handle = init(mode, version)
        assert handle
        commands, expected = [], []

        def check(command, value):
            commands.append(command)
            expected.append(str(value))
            return value

        def codes():
            check("code", code(handle))
            check("error", json.dumps(error(handle).decode()))
            check("error", json.dumps(error(handle).decode()))

        def read(name):
            data = (folder / name).read_bytes()
            return check(f"header {name}", header(handle, data, len(data)))

        def set_value(param, value):
            return check(f"set {param} {value}", set_param(handle, param, value))

        def encode(name):
            out, size = h(), s()
            rc = compress(handle, samples, width, 0, height, 0, c.byref(out), c.byref(size))
            check(f"encode samples.raw {name} {width} {height}", rc)
            if rc == 0:
                reference[name] = c.string_at(out, size.value)
            free(out)

        def decode(name, out, w, height):
            data = (folder / name).read_bytes()
            buf = c.create_string_buffer(w * height * 3)
            rc = decompress(handle, data, len(data), buf, 0, 0)
            check(f"decode {name} {out} {w} {height}", rc)
            if rc == 0:
                reference[out] = buf.raw

        if mode == 0:
            for size in (0, 1, 31, 32, 33, 4096, 65537, c.c_size_t(-1).value):
                pointer = alloc(size)
                if pointer:
                    pattern = bytes((13 * index) % 256 for index in range(size))
                    c.memmove(pointer, pattern, size)
                    check(f"alloc {size}", f"{size} {sum(c.string_at(pointer, size))}")
                else:
                    check(f"alloc {size}", "NULL")
                free(pointer)

        for param in range(-1, 27):
            check(f"get {param}", get_param(handle, param))
        for param in range(-1, 27):
            for value in (-2147483648, -1, 0, 1, 2, 4, 6, 7, 8, 16, 100, 2047, 2048, 65535, 2147483647):
                if set_value(param, value) == -1:
                    codes()
                check(f"get {param}", get_param(handle, param))
        for first, second in ((18, 19), (19, 18)):
            set_value(first, 17)
            set_value(second, 0)
            check(f"get {first}", get_param(handle, first))
            set_value(second, 9)
            check(f"get {first}", get_param(handle, first))

        if mode == 0:
            for param, val in ((0, 0), (1, 1), (2, 0), (3, 84), (4, 2), (7, 8), (8, -1),
                               (10, 0), (11, 0), (12, 0), (14, 0), (15, 0), (16, 1), (17, 0),
                               (18, 0), (19, 0), (20, 144), (21, 96), (22, 1), (23, 0),
                               (24, 0), (25, 2)):
                assert set_value(param, val) == 0
            encode("first.jpg")
            encode("second.jpg")
            assert reference["first.jpg"] == reference["second.jpg"]
            assert set_value(10, 1) == 0
            assert set_value(1, 0) == 0
            encode("third.jpg")
            assert reference["first.jpg"] != reference["third.jpg"]
            assert set_value(4, 7) == 0
            encode("new-sampling.jpg")
            assert set_value(12, 1) == 0
            encode("progressive.jpg")
            for name in ("first.jpg", "new-sampling.jpg", "progressive.jpg"):
                (folder / f"ref-{name}").write_bytes(reference[name])
            tables, image = abbreviated(reference["first.jpg"])
            (folder / "tables.jpg").write_bytes(tables)
            (folder / "abbrev.jpg").write_bytes(image)
            image = reference["first.jpg"]
            assert image[6:11] == b"JFIF\0"
            profile = b"ICC_PROFILE\0\x01\x01persistent profile"
            (folder / "profile.jpg").write_bytes(
                image[:2] + b"\xff\xe2" + (len(profile) + 2).to_bytes(2, "big") + profile + image[2:])
            (folder / "warning.jpg").write_bytes(image[:11] + b"\x02" + image[12:])
            check("scale 1 2", scale(handle, Factor(1, 2)))
            codes()
            read("ref-first.jpg")
            codes()
        else:
            for param, val in ((0, 0), (1, 0), (9, 0), (10, 0), (13, 0), (23, 0),
                               (24, 0), (25, 2)):
                set_value(param, val)
            check("crop 0 1 0 0", crop(handle, Region(0, 1, 0, 0)))
            codes()
            assert read("tables.jpg") == 0
            assert check("get 5", get_param(handle, 5)) == -1
            assert read("ref-new-sampling.jpg") == 0
            check("get 4", get_param(handle, 4))
            assert read("profile.jpg") == 0
            assert read("tables.jpg") == 0
            ptr, size = h(), s()
            assert get_icc(handle, c.byref(ptr), c.byref(size)) == 0
            assert c.string_at(ptr, size.value) == b"persistent profile"
            check("profile", size.value)
            free(ptr)
            assert read("abbrev.jpg") == 0
            for p in range(4, 9):
                check(f"get {p}", get_param(handle, p))
            assert read("tables.jpg") == 0
            for p in (4, 5, 6, 7, 8, 12, 14, 15, 16, 17, 20, 21, 22):
                check(f"get {p}", get_param(handle, p))
            check("scale 2 4", scale(handle, Factor(2, 4)))
            codes()
            assert check("scale 1 2", scale(handle, Factor(1, 2))) == 0
            check("crop 1 0 0 0", crop(handle, Region(1, 0, 0, 0)))
            codes()
            assert check("crop 8 2 0 0", crop(handle, Region(8, 2, 0, 0))) == 0
            set_value(1, 1)
            decode("abbrev.jpg", f"crop-{mode}-{version}.raw", 10, 12)
            decode("ref-first.jpg", f"reuse-{mode}-{version}.raw", 10, 12)
            assert reference[f"crop-{mode}-{version}.raw"] == reference[f"reuse-{mode}-{version}.raw"]
            assert check("crop 0 0 0 0", crop(handle, Region(0, 0, 0, 0))) == 0
            decode("abbrev.jpg", f"uncropped-{mode}-{version}.raw", 18, 14)
            assert set_value(13, 1) == 0
            decode("ref-progressive.jpg", f"limit-{mode}-{version}.raw", 18, 14)
            codes()
            assert set_value(13, 0) == 0
            decode("ref-progressive.jpg", f"progressive-{mode}-{version}.raw", 18, 14)
            assert read("bad.jpg") == -1
            codes()
            assert read("warning.jpg") == -1
            codes()
            set_value(0, 1)
            assert read("warning.jpg") == -1
            codes()
            assert read("ref-first.jpg") == 0
            codes()

        destroy(handle)
        run = subprocess.run([rust, str(mode), str(version)], cwd=folder,
                             input="\n".join(commands) + "\n", text=True, capture_output=True, check=True)
        actual = run.stdout.splitlines()
        assert len(actual) == len(expected), (len(actual), len(expected), run.stderr)
        for index, (got, want) in enumerate(zip(actual, expected)):
            assert got == want, (mode, version, index, commands[index-2:index+1], got, want)
        for name, content in reference.items():
            assert (folder / name).read_bytes() == content, (mode, version, name)
        count += len(commands)
    print(f"TurboJPEG handles: {count} state, operation and diagnostic observations and {len(reference)} outputs matched")


if __name__ == "__main__":
    main()
