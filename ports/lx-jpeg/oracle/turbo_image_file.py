"""Compare TurboJPEG's BMP and Netpbm loaders and writers."""
import ctypes as c
import hashlib
from itertools import product
import os
import struct

from compare import ROOT, WORK, invoke
from turbojpeg import CHANNELS, DLL, SHA256, signature


def bmp(width, height, depth, *, os2=False, colored=False):
    entries = 9 if not os2 else 256
    palette = b""
    if depth == 8:
        palette = b"".join(bytes((i, i * 3 % 256 if colored else i, i, 0))[:3 if os2 else 4]
                           for i in range(entries))
    header = (struct.pack("<IHHHH", 12, width, height, 1, depth) if os2 else
              struct.pack("<IiiHHIIiiII", 40, width, height, 1, depth, 0, 0, 3207, 4408,
                          entries if depth == 8 else 0, 0))
    size = 14 + len(header) + len(palette)
    stride = ((width * depth // 8 + 3) // 4) * 4
    data = bytearray((i * 173 + i // 3 * 21) & 255 for i in range(stride * height))
    if depth == 8:
        data = bytes(v % entries for v in data)
    return struct.pack("<2sIII", b"BM", size + len(data), 0, size) + header + palette + data


def netpbm(gray, raw, maximum):
    width, height = 7, 5
    count = width * height * (1 if gray else 3)
    samples = [(i * 169 + i // 5 * 31) % (maximum + 1) for i in range(count)]
    magic = (5 if gray else 6) if raw else (2 if gray else 3)
    header = f"P{magic}\n# comment\n{width} {height}\n{maximum}\n".encode()
    if raw:
        return header + (bytes(samples) if maximum < 256 else struct.pack(f">{count}H", *samples))
    return header + " ".join(map(str, samples)).encode()


def main():
    assert hashlib.sha256(DLL.read_bytes()).hexdigest() == SHA256
    os.add_dll_directory(str(DLL.parent))
    dll = c.CDLL(str(DLL))
    folder = WORK / "turbo-image-file"
    folder.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/turbo_image_file.exe"
    init = signature(dll, "tj3InitVersion", c.c_void_p, c.c_int, c.c_int)
    destroy = signature(dll, "tj3Destroy", None, c.c_void_p)
    free = signature(dll, "tj3Free", None, c.c_void_p)
    get_error = signature(dll, "tj3GetErrorStr", c.c_char_p, c.c_void_p)
    set_param = signature(dll, "tj3Set", c.c_int, c.c_void_p, c.c_int, c.c_int)
    get_param = signature(dll, "tj3Get", c.c_int, c.c_void_p, c.c_int)
    loaders = {bits: signature(dll, f"tj3LoadImage{bits}", c.c_void_p, c.c_void_p, c.c_char_p,
                               c.POINTER(c.c_int), c.c_int, c.POINTER(c.c_int), c.POINTER(c.c_int))
               for bits in (8, 12, 16)}
    savers = {bits: signature(dll, f"tj3SaveImage{bits}", c.c_int, c.c_void_p, c.c_char_p,
                               c.c_void_p, *[c.c_int]*4) for bits in (8, 12, 16)}
    src, port = folder / "input", folder / "loaded.bin"
    load_count = rejected = 0
    bmps = [bmp(7, 5, bits, os2=os2, colored=colored)
            for os2, (bits, colored) in product((False, True), ((8, False), (8, True), (24, False), (32, False)))]
    ppms = [netpbm(*args) for args in product((False, True), (False, True), (1, 31, 255, 1023, 65535))]
    for data, storage, style in product(bmps + ppms, (8, 12, 16), (0, 1)):
        if data.startswith(b"BM") and storage != 8:
            continue
        bits = storage if style == 0 else storage - 3
        src.write_bytes(data)
        for pixel_format in range(-1, 12):
            handle = init(0, 3002001)
            width, height, pf = c.c_int(), c.c_int(), c.c_int(pixel_format)
            alignment = 1 if not style else 8
            buffer = None
            try:
                assert set_param(handle, 1, style) == 0
                assert set_param(handle, 7, bits) == 0
                buffer = loaders[storage](handle, os.fsencode(src), c.byref(width), alignment,
                                          c.byref(height), c.byref(pf))
                result = invoke(rust, "load", src, port, storage, bits, pixel_format, style, alignment, check=False)
                if not buffer:
                    assert result.returncode, (data[:18], storage, pixel_format, get_error(handle))
                    rejected += 1
                    continue
                assert result.returncode == 0, (data[:18], storage, pixel_format, result.stderr)
                geometry = tuple(map(int, result.stdout.split()[:3]))
                assert geometry == (width.value, height.value, pf.value), geometry
                if data.startswith(b"BM") and int.from_bytes(data[14:18], "little") == 40:
                    assert tuple(map(int, result.stdout.split()[3:])) == tuple(
                        get_param(handle, key) for key in (22, 20, 21))
                pixel_width = width.value * CHANNELS[pf.value]
                pitch = (pixel_width + alignment - 1) // alignment * alignment
                count = pitch * height.value
                expected = ((c.c_uint8 if storage == 8 else c.c_uint16) * count).from_address(buffer)
                actual = struct.unpack(f"<{count}H", port.read_bytes())
                undefined = {2: 3, 3: 3, 4: 0, 5: 0}.get(pf.value)
                if pf.value == 3 and data.startswith(b"BM"):
                    offset = 24 if int.from_bytes(data[14:18], "little") == 12 else 28
                    if data[offset] == 32:
                        undefined = None
                for row in range(height.value):
                    for i in range(pixel_width):
                        if undefined is None or i % 4 != undefined:
                            index = row * pitch + i
                            assert actual[index] == expected[index], (data[:32], storage, pf.value, i,
                                                                       actual[index], expected[index])
                load_count += 1
            finally:
                if buffer:
                    free(buffer)
                destroy(handle)

    save_count = 0
    for storage, pixel_format, bottom_up, ext in product((8, 12, 16), range(12), (0, 1), ("BMP", "pnm")):
        if ext == "BMP" and storage != 8:
            continue
        bits = storage - 3 if bottom_up and ext != "BMP" else storage
        width, height = 7, 5
        pitch = width * CHANNELS[pixel_format] + (3 if bottom_up else 0)
        samples = [(i * 143 + i // 7 * 19) & ((1 << bits) - 1) for i in range(pitch * height)]
        reference_path, port_path = folder / f"dll.{ext}", folder / f"rust.{ext}"
        src.write_bytes(struct.pack(f"<{len(samples)}H", *samples))
        data = bytes(samples) if storage == 8 else src.read_bytes()
        handle = init(0, 3002001)
        try:
            for key, val in ((1, bottom_up), (7, bits), (20, 32), (21, 44), (22, 2)):
                assert set_param(handle, key, val) == 0
            assert savers[storage](handle, os.fsencode(reference_path), data, width, pitch, height, pixel_format) == 0, get_error(handle)
        finally:
            destroy(handle)
        invoke(rust, "save", src, port_path, storage, bits, pixel_format, bottom_up, pitch, width, height)
        assert port_path.read_bytes() == reference_path.read_bytes(), (storage, bits, pixel_format, bottom_up, ext)
        save_count += 1
    print(f"TurboJPEG image I/O matched: {load_count} loads, {save_count} saved files, {rejected} rejected loads")


if __name__ == "__main__":
    main()
