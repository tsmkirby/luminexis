"""Capture the AMaZE CFA, green and three gradient planes on the shipped worker."""
import ctypes as c
import hashlib
import os
import subprocess

from bayer_preview import AMAZE, BIN, PHASES, ROOT, WORK, aligned_floats, digest


def main():
    assert hashlib.sha256(AMAZE.read_bytes()).hexdigest() == (
        "65c963ec9b6ef8eca3eb83ad4008de296f347c5ce6632e784e1b6bc1e2cd5bae")
    work = WORK / "advanced"
    temp = work / "gcc-tmp"
    temp.mkdir(parents=True, exist_ok=True)
    obj = work / "amaze_prefix.obj"
    dll = work / "amaze_prefix.dll"
    subprocess.run([BIN / "objcopy.exe", "--globalize-symbol=amaze_demosaic._omp_fn.0",
                    AMAZE, obj], check=True, timeout=120)
    env = dict(os.environ, PATH=f"{BIN};{os.environ['PATH']}",
               TMP=str(temp), TEMP=str(temp), TMPDIR=str(temp))
    subprocess.run([BIN / "gcc.exe", "-O2", "-shared", "-fopenmp",
                    ROOT / "cref/amaze_prefix.c", obj, "-o", dll],
                   check=True, env=env, timeout=120)
    with os.add_dll_directory(str(BIN)):
        omp = c.CDLL("libgomp-1.dll")
        wrapper = c.CDLL(str(dll))
    omp.omp_set_num_threads(1)
    capture = wrapper.capture_amaze_prefix
    ptr = c.POINTER(c.c_float)
    capture.argtypes = [ptr, ptr, c.c_int, c.c_int, c.c_uint32, ptr, c.c_int]
    capture.restype = c.c_int
    for case, (width, height) in enumerate(((33, 35), (289, 257))):
        src = aligned_floats(width * height)
        src[:] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
                  for y in range(height) for x in range(width)]
        out = aligned_floats(width * height * 4)
        tiles = ((width + 143) // 128) * ((height + 143) // 128)
        scratch = aligned_floats(tiles * 5 * 160 * 160)
        assert capture(src, out, width, height, PHASES[0], scratch, tiles) == tiles
        data = bytes(scratch)
        (work / f"amaze-prefix-{case}.f32").write_bytes(data)
        # Subsequent passes in each tile overwrite parts of the reused scratch.
        # Pin the lanes written by the two stages under test in each tile.
        written = bytearray()
        index = 0
        for top in range(-16, height, 128):
            for left in range(-16, width, 128):
                rows, cols = min(160, height + 16 - top), min(160, width + 16 - left)
                for plane in range(5):
                    edge = 0 if plane < 2 else 2
                    for row in range(edge, rows - edge):
                        start = index + row * 160
                        written.extend(data[4 * (start + edge):4 * (start + cols - edge)])
                    index += 160 * 160
        print(f"{width}x{height}: {tiles} tiles, {len(written) // 4} written lanes, FNV {digest(written)}")


if __name__ == "__main__":
    main()
