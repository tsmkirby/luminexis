"""Search step 1.2's remaining degrees of freedom against the shipped `VH_Dir` plane.

`cref/probe/vh1.py` established the mirror is exact (`vs port 0`) and that the port's groupings
are already the best of the 18 combinations. What it did not vary:

- the peeled tail's tree per copy (the port uses `_2359`, `_769`, `_1933`, `_1933`);
- the body/tail boundary;
- `bufferV`'s own two statements (`rcd.c:189`, `:209`), which `hp7` is assumed to serve.

Each is varied against the traced shipped plane, over every lane, so the answer does not depend on
the end-to-end score.

    python cref/probe/vhsearch.py <fixture> [tile_v] [tile_h]
"""

import itertools
import json
import os
import re
import struct
import subprocess
import sys
from collections import Counter

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
W = 112
W1, W2, W3 = W, 2 * W, 3 * W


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


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


EPSSQ = f32(1e-10)
A3, A6 = f32(3.0), f32(6.0)


def hp7(m3, m1, p1, p3, m2, p2, c0):
    return add(sub(add(m3, p3), p1), sub(sub(mul(c0, A6), m1), mul(add(m2, p2), A3)))


def src7(m3, m1, p1, p3, m2, p2, c0):
    """The source's own `(a3 - a1 - b1 + b3) - 3*(a2 + b2) + 6*a0`, left-associative."""
    return add(sub(sub(sub(add(m3, p3), m1), p1), mul(add(m2, p2), A3)), mul(c0, A6))


def lane0(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(p3, p1), add(m1, mul(add(p2, m2), A3))), add(m3, mul(c0, A6)))


def lane1(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(mul(c0, A6), p1), m1), sub(add(m3, p3), mul(add(m2, p2), A3)))


def lane2(m3, m2, m1, c0, p1, p2, p3):
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(p1, m1)))


def lane3(m3, m2, m1, c0, p1, p2, p3):
    return hp7(m3, m1, p1, p3, m2, p2, c0)


def tail_a(m3, m2, m1, c0, p1, p2, p3):
    """`_2359`: `(6*c0 + (m3 + p3)) - (3*(m2 + p2) + (m1 + p1))`."""
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(m1, p1)))


def tail_b(m3, m2, m1, c0, p1, p2, p3):
    """`_769`: `((m3 + p3) - m1) + ((6*c0 - p1) - 3*(m2 + p2))`."""
    return add(sub(add(m3, p3), m1), sub(sub(mul(c0, A6), p1), mul(add(m2, p2), A3)))


def tail_c(m3, m2, m1, c0, p1, p2, p3):
    """`_1933`: `((m3 + p3) - p1) + ((6*c0 - m1) - 3*(p2 + m2))`."""
    return add(sub(add(m3, p3), p1), sub(sub(mul(c0, A6), m1), mul(add(p2, m2), A3)))


TAILS = {'a': tail_a, 'b': tail_b, 'c': tail_c, '0': lane0, '1': lane1, '2': lane2, '3': lane3}
BODY = [lane0, lane1, lane2, lane3]


def main():
    name = sys.argv[1]
    tv = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    th = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    p = os.path.join(FIX, name)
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
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    dirs = [os.path.join(D, 'vh1_ship'), os.path.join(D, 'vh1_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((os.path.join(D, 'trace_ship.exe'), dirs[0]),
                   (os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe'), dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed' % os.path.basename(exe))
    cfa = load(os.path.join(dirs[0], 'cfa.f32'))
    ship = load(os.path.join(dirs[0], 'vh.f32'))

    lanes = [(r_, c_) for r_ in range(4, tile_rows - 4) for c_ in range(4, tile_cols - 4)]

    def plane(vtree, tails, boundary):
        def hsq(off, i):
            taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
            if off < boundary:
                t = BODY[off & 3](*taps)
            else:
                k = min(off - boundary, len(tails) - 1)
                t = TAILS[tails[k]](*taps)
            return mul(t, t)

        def vsq(i):
            v = vtree(cfa[i - W3], cfa[i - W1], cfa[i + W1], cfa[i + W3],
                      cfa[i - W2], cfa[i + W2], cfa[i])
            return mul(v, v)

        bv = [[f32(0.0)] * (W - 8) for _ in range(3)]
        vh = [f32(0.0)] * (W * W)
        for row in range(3, min(max(tile_rows - 3, 0), 5)):
            for col in range(4, max(tile_cols - 4, 0)):
                bv[row - 3][col - 4] = vsq(row * W + col)
        v0, v1, v2 = 0, 1, 2
        for row in range(4, max(tile_rows - 4, 0)):
            bh = [f32(0.0)] * W
            for col in range(3, max(tile_cols - 3, 0)):
                bh[col - 3] = hsq(col - 3, row * W + col)
            for col in range(4, max(tile_cols - 4, 0)):
                bv[v2][col - 4] = vsq((row + 1) * W + col)
            for col in range(4, max(tile_cols - 4, 0)):
                i = row * W + col
                vs = max(add(bv[v2][col - 4], add(bv[v1][col - 4], bv[v0][col - 4])), EPSSQ)
                hs = max(add(bh[col - 2], add(bh[col - 3], bh[col - 4])), EPSSQ)
                vh[i] = f32(vs / add(vs, hs))
            v0, v1, v2 = v1, v2, v0
        return vh

    base_boundary = 4 * ((tile_cols - 11) // 4 + 1) if tile_cols > 10 else 0
    print('%s tile (%d,%d) %dx%d: %d interior lanes, body ends at %d'
          % (name, tv, th, tile_rows, tile_cols, len(lanes), base_boundary))

    def score(vt, tails, boundary):
        got = plane(vt, tails, boundary)
        return sum(1 for r_, c_ in lanes if bits(got[r_ * W + c_]) != bits(ship[r_ * W + c_]))

    cur = ('a', 'b', 'c', 'c')
    print('  port tail set (%s) at the dump boundary: %d' % (','.join(cur), score(hp7, cur, base_boundary)))

    # Every tail tree per copy, one copy at a time (the tail is at most four columns wide).
    best = score(hp7, cur, base_boundary)
    bestset = cur
    for k in range(4):
        for name_t in TAILS:
            trial = list(bestset)
            trial[k] = name_t
            s = score(hp7, tuple(trial), base_boundary)
            if s < best:
                best, bestset = s, tuple(trial)
        print('  after copy %d: %s -> %d' % (k, ','.join(bestset), best))

    # Boundary -4, 0, +4 around the dump's trip count.
    for delta in (-4, 0, 4):
        print('  boundary %+d: %d' % (delta, score(hp7, bestset, max(0, base_boundary + delta))))

    # The vertical tree, one alternative at a time.
    for label, vt in (('hp7', hp7), ('src', src7), ('lane0', lane0), ('lane3', lane3)):
        print('  vertical tree %-5s: %d' % (label, score(vt, bestset, base_boundary)))
    print('  best: %s boundary %d -> %d of %d'
          % (','.join(bestset), base_boundary, best, len(lanes)))


main()
