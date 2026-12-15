"""Solve step 1.2 against the shipped build's own `VH_Dir`, with the port's tree map held fixed.

`cref/probe/hsweep.py` scored every rotation and permutation of the horizontal lane map, and the
port's current one is the minimum, so `rcd.c:205` is right. `VH_Dir` still differs on 2.9 % of the
interior lanes, spread evenly over lane classes and over rows - so what is left is step 1.2's own
arithmetic: `V_Stat`'s and `H_Stat`'s groupings and the ratio's denominator.

This mirrors the port exactly (a mirror that does not reproduce the port's plane is printed as
such and ignored), then scores each grouping combination against the traced shipped plane.

    python cref/probe/vh1.py <fixture> [tile_v] [tile_h]
"""

import json
import os
import re
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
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


def hp7(a3, a1, b1, b3, a2, b2, a0):
    """The port's `hp7`: `((a3 + b3) - b1) + ((6*a0 - a1) - 3*(a2 + b2))`."""
    return add(sub(add(a3, b3), b1), sub(sub(mul(a0, A6), a1), mul(add(a2, b2), A3)))


def lane0(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(p3, p1), add(m1, mul(add(p2, m2), A3))), add(m3, mul(c0, A6)))


def lane1(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(mul(c0, A6), p1), m1), sub(add(m3, p3), mul(add(m2, p2), A3)))


def lane2(m3, m2, m1, c0, p1, p2, p3):
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(p1, m1)))


def tail1(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(add(m3, p3), m1), sub(sub(mul(c0, A6), p1), mul(add(m2, p2), A3)))


def tail0(m3, m2, m1, c0, p1, p2, p3):
    """`_2359`: `(6*c0 + (m3 + p3)) - (3*(m2 + p2) + (m1 + p1))`."""
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(m1, p1)))


def tail2(m3, m2, m1, c0, p1, p2, p3):
    """`_1933`: `((m3 + p3) - p1) + ((6*c0 - m1) - 3*(p2 + m2))`."""
    return add(sub(add(m3, p3), p1), sub(sub(mul(c0, A6), m1), mul(add(p2, m2), A3)))


BODY = [lane0, lane1, lane2, lambda m3, m2, m1, c0, p1, p2, p3: hp7(m3, m1, p1, p3, m2, p2, c0)]
# The port's peeled copies, in order: k=0 -> `_2359`, k=1 -> `_769`, k=2 and k=3 -> `_1933`.
TAILS = {'_2359,_769,_1933': [tail0, tail1, tail2, tail2]}

TRIS = {
    'r': lambda a, b, c: add(a, add(b, c)),
    'l': lambda a, b, c: add(add(a, b), c),
    'm': lambda a, b, c: add(add(a, c), b),
}


def body_cols(tile_cols):
    return 4 * ((tile_cols - 11) // 4 + 1) if tile_cols > 10 else 0


def vh_plane(cfa, tile_rows, tile_cols, vg, hg, den, tails=None):
    bc = body_cols(tile_cols)
    tails = tails or [tail0, tail1, tail2, tail2]

    def hsq(off, i):
        taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
        if off < bc:
            t = BODY[off & 3](*taps)
        else:
            k = off - bc
            t = tails[k if k < len(tails) else len(tails) - 1](*taps)
        return mul(t, t)

    def vsq(i):
        v = hp7(cfa[i - W3], cfa[i - W1], cfa[i + W1], cfa[i + W3],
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
            vs = max(TRIS[vg](bv[v2][col - 4], bv[v1][col - 4], bv[v0][col - 4]), EPSSQ)
            hs = max(TRIS[hg](bh[col - 2], bh[col - 3], bh[col - 4]), EPSSQ)
            vh[i] = f32(vs / add(vs, hs)) if den == 'V+H' else f32(vs / add(hs, vs))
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
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    dirs = [os.path.join(D, 'vh1_ship'), os.path.join(D, 'vh1_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((os.path.join(D, 'trace_ship.exe'), dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed: %s' % (os.path.basename(exe), r.stderr.decode()[:200]))
    cfa = load(os.path.join(dirs[0], 'cfa.f32'))
    ship = load(os.path.join(dirs[0], 'vh.f32'))
    port = load(os.path.join(dirs[1], 'vh.f32'))

    lanes = [(r_, c_) for r_ in range(4, tile_rows - 4) for c_ in range(4, tile_cols - 4)]
    print('%s tile (%d,%d): %d interior lanes' % (name, tv, th, len(lanes)))

    rows = []
    for vg in TRIS:
        for hg in TRIS:
            for den in ('V+H', 'H+V'):
                got = vh_plane(cfa, tile_rows, tile_cols, vg, hg, den)
                s_ship = sum(1 for r_, c_ in lanes
                             if bits(got[r_ * W + c_]) != bits(ship[r_ * W + c_]))
                s_port = sum(1 for r_, c_ in lanes
                             if bits(got[r_ * W + c_]) != bits(port[r_ * W + c_]))
                rows.append((s_ship, s_port, vg, hg, den))
    rows.sort()
    print('  V H den      vs shipped   vs port')
    for s_ship, s_port, vg, hg, den in rows:
        print('  %s %s %-4s   %6d/%-6d %6d%s'
              % (vg, hg, den, s_ship, len(lanes), s_port,
                 '' if s_port == 0 else '   <- model is not the port'))


if __name__ == '__main__':
    main()
