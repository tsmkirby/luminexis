"""Reproduce the shipped `VH_Dir` plane from the shipped `cfa` plane, in Python.

`cref/build_trace.py` dumps each intermediate tile plane out of the *shipped* build
(`cref/trace_ship.exe`), which sidesteps the difficulty that made `cref/probe/hpmap.py` useless: a
standalone copy of `rcd.c:205` is not the shipped loop, because the shipped one is software
pipelined and its lanes share loads across iterations.

So: take the shipped `cfa` plane, run step 1.1 and 1.2 over it in float32 under candidate
associations, and compare the result with the shipped `vh` plane. The candidate that reproduces it
bit for bit is the one the compiler emitted - measured on the real translation unit, not off the
SSA. Everything is reported as a count of differing lanes and the first few columns that differ,
so a wrong lane assignment is visible rather than averaged.

    python cref/probe/vhtrace.py <fixture> [tile_v] [tile_h]
"""

import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
W = 112
W1, W2, W3, W4 = W, 2 * W, 3 * W, 4 * W
EPSSQ = 1e-10


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


EPS = f32(1e-5)


def add(a, b):
    return f32(a + b)


def sub(a, b):
    return f32(a - b)


def mul(a, b):
    return f32(a * b)


def bits(x):
    return struct.pack('<f', f32(x))


def sq(v):
    return mul(v, v)


def load(path, n=None):
    b = open(path, 'rb').read()
    v = struct.unpack('<%df' % (len(b) // 4), b)
    return v[:n] if n else v


# ---- the seven-tap trees -------------------------------------------------------------------

def t_hp7(m3, m2, m1, c0, p1, p2, p3):
    """`((a3 + b3) - b1) + ((6*a0 - a1) - 3*(a2 + b2))`: the vertical sites' single tree."""
    return add(sub(add(p3, m3), p1), sub(sub(mul(c0, f32(6.0)), m1), mul(add(p2, m2), f32(3.0))))


TREES = {
    '_949': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(sub(p3, p1), add(m1, mul(add(p2, m2), f32(3.0)))),
        add(m3, mul(c0, f32(6.0)))),
    '_2411': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(sub(mul(c0, f32(6.0)), p1), m1),
        sub(add(m3, p3), mul(add(m2, p2), f32(3.0)))),
    '_2359': lambda m3, m2, m1, c0, p1, p2, p3: sub(
        add(mul(c0, f32(6.0)), add(m3, p3)),
        add(mul(add(m2, p2), f32(3.0)), add(p1, m1))),
    '_1933': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(add(m3, p3), p1),
        sub(sub(mul(c0, f32(6.0)), m1), mul(add(p2, m2), f32(3.0)))),
    '_769': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(add(m3, p3), m1),
        sub(sub(mul(c0, f32(6.0)), p1), mul(add(m2, p2), f32(3.0)))),
    'hp7': t_hp7,
}
TREES['_724'] = TREES['_2359']
TREES['_365'] = TREES['_769']
TREES['_805'] = TREES['_769']


def buffer_h_row(cfa, row, tile_cols, pick):
    """`bufferH` for one row, `pick(off, taps) -> tree name`."""
    out = [None] * W
    for col in range(3, tile_cols - 3):
        i = row * W + col
        taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
        out[col - 3] = sq(TREES[pick(col - 3)](*taps))
    return out


def vh_plane(cfa, tile_rows, tile_cols, body_cols, pick):
    """Steps 1.1 and 1.2, in the source's order, with `bufferV`'s rolling rows."""
    buffer_v = [[f32(0.0)] * (W - 8) for _ in range(3)]
    vh = [f32(0.0)] * (W * W)

    # Step 1.1 (rcd.c:185-190): rows 3 and 4 only.
    for row in range(3, min(max(tile_rows - 3, 0), 5)):
        for col in range(4, max(tile_cols - 4, 0)):
            i = row * W + col
            buffer_v[row - 3][col - 4] = sq(t_hp7(
                cfa[i - W3], cfa[i - W2], cfa[i - W1], cfa[i], cfa[i + W1], cfa[i + W2], cfa[i + W3]))

    v0, v1, v2 = 0, 1, 2
    for row in range(4, max(tile_rows - 4, 0)):
        buffer_h = buffer_h_row(cfa, row, tile_cols, pick)
        for col in range(4, max(tile_cols - 4, 0)):
            i = (row + 1) * W + col
            buffer_v[v2][col - 4] = sq(t_hp7(
                cfa[i - W3], cfa[i - W2], cfa[i - W1], cfa[i], cfa[i + W1], cfa[i + W2], cfa[i + W3]))
        for col in range(4, max(tile_cols - 4, 0)):
            i = row * W + col
            v_stat = max(EPSSQ, add(buffer_v[v2][col - 4], add(buffer_v[v1][col - 4], buffer_v[v0][col - 4])))
            h_stat = max(EPSSQ, add(buffer_h[col - 2], add(buffer_h[col - 3], buffer_h[col - 4])))
            vh[i] = f32(v_stat / add(v_stat, h_stat))
        v0, v1, v2 = v1, v2, v0
    return vh


def main():
    name = sys.argv[1]
    tv = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    th = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    p = os.path.join(FIX, name)
    import json
    import re
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    if 'window' in meta:
        bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    else:
        bw, bh = meta['input']['width'], meta['input']['height']
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt

    outdir = os.path.join(D, 'vhtrace')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])

    shipped_cfa = load(os.path.join(outdir, 'cfa.f32'), W * W)
    shipped_vh = load(os.path.join(outdir, 'vh.f32'), W * W)

    rowStart, colStart = tv * 92, th * 92
    tile_rows = min(min(rowStart + W, bh) - rowStart, W)
    tile_cols = min(min(colStart + W, bw) - colStart, W)
    body_cols = 4 * ((tile_cols - 11) // 4 + 1) if tile_cols > 10 else 0
    print('%s tile (%d,%d) %dx%d body_cols=%d' % (name, tv, th, tile_rows, tile_cols, body_cols))

    names8 = ['_949', '_2411', '_2359', '_1933', '_769', 'hp7']

    # The shipped `vh` plane is `V / (V + H)` where `V` depends only on `bufferV` (whose two
    # statements carry the one tree every vertical site gets) and `H` on three `bufferH` entries.
    # So each `bufferH` column can be solved for directly: try every candidate tree for it and see
    # which one makes the shipped `vh` come out bit for bit. That identifies the map by
    # measurement, column by column, on the real translation unit.
    print('  solving each bufferH column for the tree that reproduces the shipped VH:')
    solved = []
    for off in range(0, min(tile_cols - 6, 12)):
        hits = []
        for name in names8 + ['_724', '_365', '_805']:
            def pick(o, _name=name, _off=off):
                return _name if o == _off else 'hp7'
            got = vh_plane(shipped_cfa, tile_rows, tile_cols, body_cols, pick)
            # only the columns whose H window covers this bufferH entry can differ
            bad = sum(1 for r in range(4, max(tile_rows - 4, 0))
                      for c in range(4, max(tile_cols - 4, 0))
                      if bits(got[r * W + c]) != bits(shipped_vh[r * W + c]))
            hits.append((bad, name))
        hits.sort()
        solved.append((off, hits[0][1], hits[0][0], hits[1][0] if len(hits) > 1 else None))
    for off, name, best, second in solved:
        print('    col-3 %3d  %-6s  %d differ   (next best %s)' % (off, name, best, second))


main()
