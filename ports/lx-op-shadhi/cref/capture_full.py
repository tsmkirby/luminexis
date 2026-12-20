"""Capture a full-resolution Lab input using the existing headless CPU bridge."""
import ctypes as c
import os
from pathlib import Path
import shutil

crate = Path(__file__).resolve().parents[1]
root = crate.parents[1]
runtime = root / "luminexis/runtime/darktable"
out = crate / "target/cref/full"
out.mkdir(parents=True, exist_ok=True)
for name in ("config", "cache"):
    (out / name).mkdir(exist_ok=True)
raw = out / "leica.dng"
shutil.copyfile(root / "bench/work/corpus/leica.dng", raw)
os.environ["OMP_NUM_THREADS"] = "6"
os.environ["PATH"] = str(runtime / "bin") + os.pathsep + os.environ["PATH"]
os.add_dll_directory(str(runtime / "bin"))
dll = c.CDLL(str(runtime / "bin/dtbridge.dll"))

def function(name, args, result=c.c_int):
    f = getattr(dll, name)
    f.argtypes = args
    f.restype = result
    return f

err = function("dtb_last_error", [], c.c_char_p)

def check(code):
    if code != 0:
        raise RuntimeError(err().decode(errors="replace"))

def path(p):
    return str(p).encode("utf-8")

init = function("dtb_init", [c.c_char_p] * 3)
check(init(path(runtime / "share/darktable"), path(out / "config"), path(out / "cache")))
try:
    load = function("dtb_load", [c.c_char_p])
    image = load(path(raw))
    if image <= 0:
        raise RuntimeError(err())
    add = function("dtb_add_module", [c.c_int, c.c_char_p])
    check(add(image, b"shadhi"))
    render = function("dtb_render_filter", [c.c_int, c.c_int, c.c_int,
                     c.c_char_p, c.c_void_p, c.c_size_t,
                     c.POINTER(c.c_int), c.POINTER(c.c_int)])
    capacity = 6100 * 4100 * 4
    pixels = (c.c_float * capacity)()
    w, h = c.c_int(), c.c_int()
    check(render(image, 0, 0, b"pre:shadhi", pixels, c.sizeof(pixels), c.byref(w), c.byref(h)))
    print("Lab input", w.value, h.value)
    assert w.value > 5000 and h.value > 3500
    with (out / "leica.lab.f32").open("wb") as f:
        f.write(memoryview(pixels).cast("B")[:w.value * h.value * 16])
    (out / "dims.txt").write_text(f"{w.value} {h.value}\n")
finally:
    function("dtb_shutdown", [], None)()
