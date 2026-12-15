"""Measure, column by column, which association the shipped build uses for `rcd.c:205`.

`cref/probe/hpmap.py` compares one random plane per column, which usually leaves several candidate
trees indistinguishable - they agree on that particular input. This intersects the matching sets
over many planes, so each column's tree is identified uniquely (or as a small equivalence class of
trees that are exactly equal for all inputs).

    python cref/probe/hpmap2.py [tileCols]
"""

import os
import random
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref', 'probe')
W = 112
PLANES = 60


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def sub(a, b):
    return f32(a - b)


def mul(a, b):
    return f32(a * b)


A, B = f32(3.0), f32(6.0)


def trees(m3, m2, m1, c0, p1, p2, p3):
    """Every candidate association, evaluated with float32 rounding at each operation."""
    six = lambda x: mul(x, B)
    three = lambda x: mul(x, A)
    out = {}
    # the SLP body's four lanes, from bb 141
    out['_949'] = add(sub(sub(p3, p1), add(m1, three(add(p2, m2)))), add(m3, six(c0)))
    out['_2411'] = add(sub(sub(six(c0), p1), m1), sub(add(m3, p3), three(add(m2, p2))))
    out['_2359'] = sub(add(six(c0), add(m3, p3)), add(three(add(m2, p2)), add(p1, m1)))
    out['_1933'] = add(sub(add(m3, p3), p1), sub(sub(six(c0), m1), three(add(p2, m2))))
    # the peeled tail's trees, from bb 144/147/151/152
    out['_724'] = out['_2359']
    out['_769'] = add(sub(add(m3, p3), m1), sub(sub(six(c0), p1), three(add(m2, p2))))
    out['_365'] = add(sub(add(m3, p3), p1), sub(sub(six(c0), m1), three(add(p2, m2))))
    out['_805'] = add(sub(sub(six(c0), m1), three(add(p2, m2))), sub(add(m3, p3), p1))
    # the tree the vertical and diagonal sites use, and the source's own expression
    out['hp7'] = add(sub(add(p3, m3), p1), sub(sub(six(c0), m1), three(add(p2, m2))))
    out['src'] = add(sub(add(sub(sub(m3, m1), p1), p3), three(add(m2, p2))), six(c0))
    return {k: mul(v, v) for k, v in out.items()}


def main():
    tile_cols = int(sys.argv[1]) if len(sys.argv) > 1 else W
    exe = os.path.join(D, 'hpmap.exe')
    if not os.path.exists(exe):
        raise SystemExit('run cref/probe/hpmap.py once to build hpmap.exe')
    cols = list(range(3, tile_cols - 3))
    alive = {off: None for off in range(len(cols))}
    rng = random.Random(4242)
    inp = os.path.join(D, 'hpmap_in.f32')
    outp = os.path.join(D, 'hpmap_out.f32')

    for _ in range(PLANES):
        plane = [f32(rng.random() * 4.0 - 1.0) for _ in range(W * W)]
        with open(inp, 'wb') as f:
            f.write(b''.join(struct.pack('<f', v) for v in plane))
        row = rng.randrange(4, W - 4)
        subprocess.run([exe, inp, str(row), str(tile_cols), outp], check=True)
        got = struct.unpack('<%df' % W, open(outp, 'rb').read())
        for off, col in enumerate(cols):
            idx = row * W + col
            taps = [plane[idx + d] for d in (-3, -2, -1, 0, 1, 2, 3)]
            hit = {k for k, v in trees(*taps).items() if bits(v) == bits(got[col - 3])}
            alive[off] = hit if alive[off] is None else (alive[off] & hit)

    named = {}
    runs = []
    for off in range(len(cols)):
        key = '|'.join(sorted(alive[off])) or 'NONE'
        named.setdefault(key, []).append(off)
        if runs and runs[-1][2] == key:
            runs[-1] = (runs[-1][0], off, key)
        else:
            runs.append((off, off, key))
    print('tileCols=%d over %d planes' % (tile_cols, PLANES))
    for lo, hi, key in runs:
        print('  col-3 %3d..%-3d  %s' % (lo, hi, key))


main()
