"""Capture selected AMaZE scratch stages on the shipped worker."""
import ctypes as c
import hashlib
import os
import struct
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
    capture.argtypes = [ptr, ptr, c.c_int, c.c_int, c.c_uint32, ptr, c.c_int,
                        c.c_uint, c.c_float]
    capture.restype = c.c_int
    for case, (width, height) in enumerate(((33, 35), (289, 257), (131, 135))):
        src = aligned_floats(width * height)
        src[:] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
                  for y in range(height) for x in range(width)]
        out = aligned_floats(width * height * 4)
        tiles = ((width + 143) // 128) * ((height + 143) // 128)
        scratch = aligned_floats(tiles * 5 * 160 * 160)
        assert capture(src, out, width, height, PHASES[0], scratch, tiles, 0, 1.0) == tiles
        data = bytes(scratch)
        (work / f"amaze-prefix-{case}.f32").write_bytes(data)
        if case == 2:
            rgb = bytes(out)
            (work / "amaze-overlapping-halo.f32").write_bytes(rgb)
            print(f"{width}x{height} overlapping halo, RGBX FNV {digest(rgb)}")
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

    for case, (width, height, phase, clip) in enumerate((
            (33, 35, 0, 1.0), (289, 257, 1, 0.625),
            (119, 95, 2, 1.5), (37, 36, 3, 1.0))):
        src = aligned_floats(width * height)
        src[:] = [((17 * x + 31 * y + 7 * x * y) % 173 - 42) / 128
                  for y in range(height) for x in range(width)]
        out = aligned_floats(width * height * 4)
        tiles = ((width + 143) // 128) * ((height + 143) // 128)
        for stage, name, lanes in (
                (8, "cardinal-weights", 160 * 80),
                (9, "refined-green", 2 * 160 * 160),
                (10, "final-scratch", 2 * 160 * 160)):
            scratch = aligned_floats(tiles * lanes)
            assert capture(src, out, width, height, PHASES[phase], scratch, tiles, stage, clip) == tiles
            (work / f"amaze-{name}-{case}.f32").write_bytes(bytes(scratch))
        (work / f"amaze-rgb-{case}.f32").write_bytes(bytes(out))
        for stage, name, planes, subsample, edge in (
                (1, "cardinal-differences", 6, 1, 4),
                (2, "diagonal-gradients", 4, 2, 6),
                (3, "bounded-differences", 2, 1, 4),
                (6, "diagonal-interpolation", 3, 2, 8),
                (7, "diagonal-combined", 2, 2, 10)):
            stride = 160 // subsample
            plane_lanes = 160 * stride
            scratch = aligned_floats(tiles * planes * plane_lanes)
            assert capture(src, out, width, height, PHASES[phase], scratch, tiles,
                           stage, clip) == tiles
            data = bytes(scratch)
            written = bytearray()
            halo = bytearray()
            index = 0
            for top in range(-16, height, 128):
                for left in range(-16, width, 128):
                    rows = min(160, height + 16 - top)
                    cols = min(160, width + 16 - left)
                    for plane in range(planes):
                        for row in range(edge, rows - edge):
                            start = index + row * stride + edge // subsample
                            green_first = (PHASES[phase] >> ((row & 7) * 4)) & 1
                            tail = 1 - green_first if stage in (6, 7) else subsample - 1
                            end = index + row * stride + (cols - edge + tail) // subsample
                            written.extend(data[4 * start:4 * end])
                        if stage == 1 and plane < 4:
                            # The variance pass reads two cells past the
                            # written rectangle along the interpolation axis.
                            if plane % 2 == 0:
                                for row in (2, 3, rows - 4, rows - 3):
                                    start = index + row * stride + 4
                                    halo.extend(data[4 * start:4 * (start + cols - 8)])
                            else:
                                for row in range(4, rows - 4):
                                    for col in (2, cols - 4):
                                        start = index + row * stride + col
                                        halo.extend(data[4 * start:4 * (start + 2)])
                        index += plane_lanes
                    if top == left == -16:
                        print(f"{case} {name} first tile: FNV {digest(written)}")
            (work / f"amaze-{name}-{case}.f32").write_bytes(written)
            if stage == 1:
                (work / f"amaze-cardinal-halo-{case}.f32").write_bytes(halo)
            print(f"{case} {name}: {len(written) // 4} lanes, FNV {digest(written)}")

        scratch = aligned_floats(tiles * 160 * 160)
        assert capture(src, out, width, height, PHASES[phase], scratch, tiles, 4, clip) == tiles
        data = bytes(scratch)
        scratch = aligned_floats(tiles * 160 * 80)
        assert capture(src, out, width, height, PHASES[phase], scratch, tiles, 5, clip) == tiles
        secondary = bytes(scratch)
        scores, flags = bytearray(), bytearray()
        majority = bytearray()
        tile_base = 0
        for top in range(-16, height, 128):
            for left in range(-16, width, 128):
                rows, cols = min(160, height + 16 - top), min(160, width + 16 - left)
                min_row, max_row, min_col, max_col = 160, 0, 160, 0
                for row in range(6, rows - 6):
                    green_first = (PHASES[phase] >> ((row & 7) * 4)) & 1
                    for col in range(6 + green_first, cols - 6, 2):
                        i = row * 80 + col // 2
                        scores.extend(data[tile_base + 4 * i:tile_base + 4 * (i + 1)])
                        flags.append(data[tile_base + 51200 + i])
                        if struct.unpack_from("<f", data, tile_base + 4 * i)[0] > 0.0:
                            min_row, max_row = min(min_row, row), max(max_row, row)
                            min_col, max_col = min(min_col, col), max(max_col, col)
                if max_row and min_row != max_row and min_col != max_col:
                    base = tile_base // 2
                    majority.extend(secondary[base + 4 * 80:base + 156 * 80])
                if top == left == -16:
                    print(f"{case} Nyquist first tile: FNV {digest(scores)}, majority FNV {digest(majority)}")
                tile_base += 102400
        (work / f"amaze-nyquist-scores-{case}.f32").write_bytes(scores)
        (work / f"amaze-nyquist-flags-{case}.u8").write_bytes(flags)
        (work / f"amaze-nyquist-majority-{case}.u8").write_bytes(majority)
        print(f"{case} Nyquist: {len(flags)} scores and flags, FNV {digest(scores)}, "
              f"{len(majority)} majority flags, FNV {digest(majority)}")


if __name__ == "__main__":
    main()
