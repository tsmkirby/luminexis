"""Cross-check the isolated capture with the staged bridge's public history API."""

import ctypes as c
import os

from run import fingerprints, MSYS, RUNTIME, WORK


def bind(dll, symbol, args):
    fn = getattr(dll, symbol)
    fn.argtypes = args
    fn.restype = c.c_int
    return fn


def expected_rows():
    arrays = []
    for line in (WORK / "matrix-1.tsv").open(encoding="utf-8"):
        cells = line.rstrip("\n").split("\t")
        if cells[0] == "S" and arrays:
            break
        if cells[0] == "O":
            arrays.append([])
        if cells[0] == "H":
            arrays[-1].append((cells[5], cells[1]))
    return ["".join(f"{i}\t{enabled}\t{op}\n" for i, (enabled, op) in enumerate(rows)) for rows in arrays]


def main():
    image = WORK / "color.jpg"
    config = WORK / "bridge-smoke"
    config.mkdir(exist_ok=True)
    bin_path = RUNTIME / "bin"
    before = fingerprints([image, bin_path / "dtbridge.dll"])
    with os.add_dll_directory(str(bin_path)), os.add_dll_directory(str(MSYS)):
        bridge = c.CDLL(str(bin_path / "dtbridge.dll"))
        bridge.dtb_last_error.restype = c.c_char_p
        bridge.dtb_shutdown.restype = None
        load = bind(bridge, "dtb_load", [c.c_char_p])
        init = bind(bridge, "dtb_init", [c.c_char_p] * 3)
        history = bind(bridge, "dtb_history", [c.c_int, c.c_char_p, c.c_size_t])
        add = bind(bridge, "dtb_add_module", [c.c_int, c.c_char_p])
        toggle = bind(bridge, "dtb_set_enabled", [c.c_int, c.c_char_p, c.c_int])
        write = bind(bridge, "dtb_set_param", [c.c_int, c.c_char_p, c.c_char_p, c.c_double])
        read = bind(bridge, "dtb_get_param", [c.c_int, c.c_char_p, c.c_char_p, c.POINTER(c.c_double)])

        def checked(result):
            if result < 0:
                raise RuntimeError(bridge.dtb_last_error())
            return result

        checked(init(os.fsencode(RUNTIME / "share/darktable"), os.fsencode(config), os.fsencode(config)))
        try:
            image_id = checked(load(os.fsencode(image)))
            buffer = c.create_string_buffer(65536)
            stages = [lambda: 0, lambda: add(image_id, b"sharpen"), lambda: toggle(image_id, b"sharpen", 0),
                      lambda: write(image_id, b"sharpen", b"amount", 1.375)]
            for stage, expected in zip(stages, expected_rows(), strict=True):
                checked(stage())
                checked(history(image_id, buffer, len(buffer)))
                assert buffer.value.decode() == expected, (buffer.value, expected)
            value = c.c_double()
            checked(read(image_id, b"sharpen", b"amount", c.byref(value)))
            assert value.value == 1.375
        finally:
            bridge.dtb_shutdown()
            assert fingerprints([image, bin_path / "dtbridge.dll"]) == before
    print("Shared bridge: four history snapshots and one numeric read matched; photo and DLL hashes unchanged.")


if __name__ == "__main__":
    main()
