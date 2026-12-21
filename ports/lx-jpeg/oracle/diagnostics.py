"""Verify all JPEG 8 format strings and the standard error-manager callback policy."""
import ctypes as c
import hashlib

from compare import ROOT, WORK, invoke


class Parameters(c.Union):
    _fields_ = [("i", c.c_int * 8), ("s", c.c_char * 80)]


class ErrorManager(c.Structure):
    _fields_ = [(name, c.c_void_p) for name in ("fatal", "emit", "output", "format", "reset")] + [
        ("code", c.c_int), ("params", Parameters), ("trace", c.c_int), ("warnings", c.c_long),
        ("table", c.POINTER(c.c_char_p)), ("last", c.c_int), ("addon", c.c_void_p),
        ("addon_first", c.c_int), ("addon_last", c.c_int),
    ]


class Common(c.Structure):
    _fields_ = [("err", c.POINTER(ErrorManager))]


def main():
    path = WORK / "libjpeg-8.dll"
    assert hashlib.sha256(path.read_bytes()).hexdigest() == (
        "22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605"
    )
    dll = c.CDLL(str(path))
    init = dll.jpeg_std_error
    init.argtypes = [c.POINTER(ErrorManager)]
    init.restype = c.POINTER(ErrorManager)
    err = ErrorManager()
    common = Common(init(c.byref(err)))
    assert err.last == 128
    proc = c.CFUNCTYPE(None, c.POINTER(Common))
    emit = c.CFUNCTYPE(None, c.POINTER(Common), c.c_int)
    fmt = c.CFUNCTYPE(None, c.POINTER(Common), c.c_void_p)
    transcript = []

    def format_message():
        buffer = c.create_string_buffer(200)
        fmt(err.format)(c.byref(common), buffer)
        return buffer.value.decode()

    for code in range(-1, err.last + 2):
        for large in (False, True):
            err.code = code
            if 0 < code <= err.last and b"%s" in err.table[code]:
                path = b"/abcdefghijklmnopqrstuvwxyz/0123456789/ABCDEFGHIJKLMNOPQRSTUVWXYZ/abcdefghijklmnopqrstuvwxyz"
                err.params.s = path[:79] if large else b"test.dat"
            elif large:
                err.params.i[:] = (-2147483648, -1, 0, 2147483647, 20000, 65, 65535, 8)
            else:
                err.params.i[:] = (1, 2, 3, 4, 5, 65, 7, 8)
            transcript.append(f"{code} {format_message()}")

    @proc
    def output(_):
        transcript.append(f"OUT {format_message()}")

    default_emit = emit(err.emit)

    @emit
    def custom_emit(common, level):
        transcript.append(f"EMIT {level} {err.code}")
        if level != 1:
            default_emit(common, level)

    err.output = c.cast(output, c.c_void_p).value
    for trace in (-1, 0, 1, 3, 5):
        for emit_message in (default_emit, custom_emit):
            err.trace = trace
            err.emit = c.cast(emit_message, c.c_void_p).value
            for code, level in ((104, 1), (84, 0), (85, 2), (121, -1), (123, -1), (84, 4), (43, None)):
                err.code = code
                err.params.i[:] = (0,) * 8
                if level is None:
                    # The default fatal handler calls output_message directly and
                    # then exits the process. Call its output hook in this probe.
                    proc(err.output)(c.byref(common))
                else:
                    emit(err.emit)(c.byref(common), level)
                transcript.append(f"STATE {err.code} {err.warnings}")
            proc(err.reset)(c.byref(common))
            transcript.append(f"RESET {err.code} {err.warnings} {err.trace}")

    actual = invoke(ROOT / "target/release/examples/diagnostics.exe").stdout.decode().splitlines()
    assert len(actual) == len(transcript), (len(actual), len(transcript))
    for got, want in zip(actual, transcript):
        assert got == want, (got, want)
    print(f"JPEG 8 diagnostics: {err.last + 1} catalog entries and {len(actual)} formatting and callback observations matched")


if __name__ == "__main__":
    main()
