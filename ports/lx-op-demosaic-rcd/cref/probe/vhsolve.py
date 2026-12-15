"""Solve step 1.2 for every association it uses, against the shipped `VH_Dir` plane.

`cref/probe/vhtrace.py` left ~40 % of the interior differing even with the best bufferH map, so
step 1.2 is not right yet and the port's 1.18 % residual is downstream of that. This solves each of
step 1.2's decisions independently on the shipped `cfa` -> shipped `vh` pair:

1. the vertical seven-tap tree (`rcd.c:189`, `:209`);
2. `V_Stat`'s and `H_Stat`'s three-term grouping;
3. the ratio's direction and denominator;
4. whether the horizontal tree map (from `vhtrace`) is right.

Each is measured, not read: the combination with the fewest differing lanes on the real shipped
planes wins, and the table shows the margin over the runner-up.

    python cref/probe/vhsolve.py <fixture> [tile_v] [tile_h]
"""

import itertools
import json
import os
import re
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
W = 112
W1, W2, W3, W4 = W, 2 * W, 3 * W, 4 * W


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


def sq(v):
    return mul(v, v)


def load(path, n):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b)[:n])


E = f32(1e-5)
E2 = f32(1e-10)
A3, A6 = f32(3.0), f32(6.0)


def hp7(m3, m2, m1, c0, p1, p2, p3):
    """`((a3 + b3) - b1) + ((6*a0 - a1) - 3*(a2 + b2))`, the tree every vertical site gets."""
    return add(sub(add(p3, m3), p1), sub(sub(mul(c0, A6), m1), mul(add(m2, p2), A3)))


def hp7_src(m3, m2, m1, c0, p1, p2, p3):
    """The source's own `(a3 - a1 - b1 + b3) - 3*(a2 + b2) + 6*a0`, left-associative."""
    return add(sub(sub(sub(add(m3, p3), m1), p1), mul(add(m2, p2), A3)), mul(c0, A6))


def hp7_alt1(m3, m2, m1, c0, p1, p2, p3):
    """`((6*c0 + (m3 + p3)) - (3*(m2 + p2) + (m1 + p1)))`: the SLP lane-2 tree."""
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(m1, p1)))


def hp7_alt2(m3, m2, m1, c0, p1, p2, p3):
    """`((p3 - p1) - (m1 + 3*(p2 + m2))) + (m3 + 6*c0)`: the SLP lane-0 tree."""
    return add(sub(sub(p3, p1), add(m1, mul(add(p2, m2), A3))), add(m3, mul(c0, A6)))


H_TREES = {
    '_949': hp7_alt2,
    '_2411': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(sub(mul(c0, A6), p1), m1), sub(add(m3, p3), mul(add(m2, p2), A3))),
    '_2359': hp7_alt1,
    '_1933': hp7,
    '_769': lambda m3, m2, m1, c0, p1, p2, p3: add(
        sub(add(m3, p3), m1), sub(sub(mul(c0, A6), p1), mul(add(m2, p2), A3))),
    'hp7': hp7,
}
V_TREES = {'hp7': hp7, 'lane0': hp7_alt2, 'lane2': hp7_alt1, 'src': hp7_src}


def tris(a, b, c):
    """Every grouping of a three-term sum."""
    return {
        '((a+b)+c)': add(add(a, b), c),
        '(a+(b+c))': add(a, add(b, c)),
        '((a+c)+b)': add(add(a, c), b),
    }


def vh_plane(cfa, tile_rows, tile_cols, body_cols, vt, hmode, vg, hg, ratio):
    VT = V_TREES[vt]
    if hmode == 'lane':
        pick = lambda off: ['_949', '_2411', '_2359', '_1933'][off & 3] if off < body_cols else '_769'
    else:
        pick = lambda off: hmode

    buffer_v = [[f32(0.0)] * (W - 8) for _ in range(3)]
    vh = [f32(0.0)] * (W * W)

    def vhp(i):
        return sq(VT(cfa[i - W3], cfa[i - W2], cfa[i - W1], cfa[i],
                     cfa[i + W1], cfa[i + W2], cfa[i + W3]))

    for row in range(3, min(max(tile_rows - 3, 0), 5)):
        for col in range(4, max(tile_cols - 4, 0)):
            buffer_v[row - 3][col - 4] = vhp(row * W + col)

    v0, v1, v2 = 0, 1, 2
    for row in range(4, max(tile_rows - 4, 0)):
        buffer_h = [None] * W
        for col in range(3, max(tile_cols - 3, 0)):
            i = row * W + col
            buffer_h[col - 3] = sq(H_TREES[pick(col - 3)](
                cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3]))
        for col in range(4, max(tile_cols - 4, 0)):
            buffer_v[v2][col - 4] = vhp((row + 1) * W + col)
        for col in range(4, max(tile_cols - 4, 0)):
            i = row * W + col
            vs = tris(buffer_v[v0][col - 4], buffer_v[v1][col - 4], buffer_v[v2][col - 4])[vg]
            hs = tris(buffer_h[col - 4], buffer_h[col - 3], buffer_h[col - 2])
            hsv = hs[hg]
            vs = max(E2, vs)
            hsv = max(E2, hsv)
            if ratio == 'V/(V+H)':
                vh[i] = f32(vs / add(vs, hsv))
            elif ratio == 'V/(H+V)':
                vh[i] = f32(vs / add(hsv, vs))
            else:
                vh[i] = f32(hsv / add(vs, hsv))
        v0, v1, v2 = v1, v2, v0
    return vh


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

    outdir = os.path.join(D, 'vhtrace')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])
    cfa = load(os.path.join(outdir, 'cfa.f32'), W * W)
    shipped = load(os.path.join(outdir, 'vh.f32'), W * W)

    rowStart, colStart = tv * 92, th * 92
    tile_rows = min(min(rowStart + W, bh) - rowStart, W)
    tile_cols = min(min(colStart + W, bw) - colStart, W)
    body_cols = 4 * ((tile_cols - 11) // 4 + 1) if tile_cols > 10 else 0

    # only the lanes step 1.2 writes
    lanes = [(row, col) for row in range(4, max(tile_rows - 4, 0))
             for col in range(4, max(tile_cols - 4, 0))]

    def score(vt, hmode, vg, hg, ratio):
        got = vh_plane(cfa, tile_rows, tile_cols, body_cols, vt, hmode, vg, hg, ratio)
        return sum(1 for row, col in lanes if bits(got[row * W + col]) != bits(shipped[row * W + col]))

    print('%s tile (%d,%d) %dx%d: %d interior lanes' % (
        name, tv, th, tile_rows, tile_cols, len(lanes)))

    # Coordinate descent: the vertical tree only moves `bufferV`, the horizontal map only moves
    # `bufferH`, and the three groupings only move the final arithmetic - so each can be solved
    # with the others held at the best value found so far. That is 4 + 7 + 3 + 3 + 2 runs instead
    # of their product, and the second pass at the end confirms nothing interacts.
    best = ['hp7', 'lane', '((a+b)+c)', '(a+(b+c))', 'V/(V+H)']

    def show(slot, what, results):
        """Print the candidates, and set slot `slot` of `best` to the winner."""
        results.sort()
        for r in results[:4]:
            print('  %-12s %6d  %s' % (what, r[0], ' '.join(str(x) for x in r[1:])))
        best[slot] = results[0][1]
        print()

    show(0, 'V tree', [(score(vt, *best[1:]), vt) for vt in V_TREES])
    show(1, 'H map', [(score(best[0], hm, *best[2:]), hm) for hm in
                      ['lane', '_949', '_2411', '_2359', '_1933', '_769', 'hp7']])
    show(2, 'V group', [(score(best[0], best[1], g, *best[3:]), g) for g in
                        ['((a+b)+c)', '(a+(b+c))', '((a+c)+b)']])
    show(3, 'H group', [(score(best[0], best[1], best[2], g, best[4]), g) for g in
                        ['((a+b)+c)', '(a+(b+c))', '((a+c)+b)']])
    show(4, 'ratio', [(score(*best[:4], r), r) for r in ['V/(V+H)', 'V/(H+V)']])
    # second pass, in case the coordinate order mattered
    show(0, 'V tree (2)', [(score(vt, *best[1:]), vt) for vt in V_TREES])
    show(1, 'H map (2)', [(score(best[0], hm, *best[2:]), hm) for hm in
                          ['lane', '_949', '_2411', '_2359', '_1933', '_769', 'hp7']])
    print('  best: %s   %d of %d interior lanes differ'
          % (' '.join(best), score(*best), len(lanes)))


main()
