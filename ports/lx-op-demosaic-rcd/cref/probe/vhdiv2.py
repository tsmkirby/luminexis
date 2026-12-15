"""Is the ratio itself lane-dependent? `rcpps` + one Newton step in the body, `divss` in the tail.

`objdump -d cref/real_tu.obj` shows the shipped `rcd_demosaic._omp_fn.0` dividing two ways:

```text
181a4  rcpps xmm2,xmm0      the vectorised body: r = rcpps(d), r' = r*(2 - d*r), a*r'
181a7  mulps xmm0,xmm2
181ad  addps xmm3,xmm2      t = 2r
181b0  mulps xmm0,xmm2      d*r*r
181b6  subps xmm2,xmm3      2r - d*r*r
...
1cea   ...                  and `divss` in the scalar tails
```

Both are `a / b` in the source; `-ffast-math` lets gcc replace the vector one with a reciprocal
estimate plus one Newton-Raphson step, which is accurate to about one ULP but does not always
round to the same float as a true division. That is a lane-dependent *division* - the one thing
the grouping search could never explain, and the reason 224 of step 4.1's lanes had no
explanation (`cref/probe/stagesolve.py`).

This measures it on `VH_Dir`, whose inputs (`cfa`) are bit-exact and whose shipped plane is dumped:

    div    a / d              what the port writes
    nr     a * nr(d)          rcpps plus one Newton step
    nr2    a * nr2(d)         two steps (the `-O3` fallback gcc emits for packed divides)

    python cref/probe/vhdiv2.py <fixture> [tile_v] [tile_h]
"""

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


def lane0(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(p3, p1), add(m1, mul(add(p2, m2), A3))), add(m3, mul(c0, A6)))


def lane1(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(sub(mul(c0, A6), p1), m1), sub(add(m3, p3), mul(add(m2, p2), A3)))


def lane2(m3, m2, m1, c0, p1, p2, p3):
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(p1, m1)))


def lane3(m3, m2, m1, c0, p1, p2, p3):
    return hp7(m3, m1, p1, p3, m2, p2, c0)


BODY = [lane0, lane1, lane2, lane3]


def tail_a(m3, m2, m1, c0, p1, p2, p3):
    return sub(add(mul(c0, A6), add(m3, p3)), add(mul(add(m2, p2), A3), add(m1, p1)))


def tail_b(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(add(m3, p3), m1), sub(sub(mul(c0, A6), p1), mul(add(m2, p2), A3)))


def tail_c(m3, m2, m1, c0, p1, p2, p3):
    return add(sub(add(m3, p3), p1), sub(sub(mul(c0, A6), m1), mul(add(p2, m2), A3)))


TAILS = [tail_a, tail_b, tail_c, tail_c]


def rcp(d, steps):
    """`rcpps` (12 significant bits) followed by `steps` Newton-Raphson refinements."""
    r = f32(1.0 / d)
    i = struct.unpack('<I', struct.pack('<f', r))[0] & 0xFFFFF000
    r = struct.unpack('<f', struct.pack('<I', i))[0]
    for _ in range(steps):
        r = f32(mul(r, sub(f32(2.0), mul(d, r))))
    return r


def divide(a, d, how):
    if how == 'div':
        return f32(a / d)
    if how == 'recip':
        return mul(a, f32(1.0 / d))
    if how == 'nr':
        return mul(a, rcp(d, 1))
    if how == 'nr2':
        return mul(a, rcp(d, 2))
    if how == 'nr0':
        return mul(a, rcp(d, 0))
    raise ValueError(how)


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

    d = os.path.join(D, 'vhdiv2')
    os.makedirs(d, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), d, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed')
    cfa = load(os.path.join(d, 'cfa.f32'))
    ship = load(os.path.join(d, 'vh.f32'))

    bc = 4 * ((tile_cols - 11) // 4 + 1) if tile_cols > 10 else 0
    lanes = [(r_, c_) for r_ in range(4, tile_rows - 4) for c_ in range(4, tile_cols - 4)]

    def plane(how, keyed):
        def hsq(off, i):
            taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
            t = BODY[off & 3](*taps) if off < bc else TAILS[min(off - bc, 3)](*taps)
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
            bh_ = [f32(0.0)] * W
            for col in range(3, max(tile_cols - 3, 0)):
                bh_[col - 3] = hsq(col - 3, row * W + col)
            for col in range(4, max(tile_cols - 4, 0)):
                bv[v2][col - 4] = vsq((row + 1) * W + col)
            for col in range(4, max(tile_cols - 4, 0)):
                i = row * W + col
                vs = max(add(bv[v2][col - 4], add(bv[v1][col - 4], bv[v0][col - 4])), EPSSQ)
                hs = max(add(bh_[col - 2], add(bh_[col - 3], bh_[col - 4])), EPSSQ)
                den = add(vs, hs)
                form = how
                if keyed:
                    form = how if (col - 4) < bc else 'div'
                vh[i] = divide(vs, den, form)
            v0, v1, v2 = v1, v2, v0
        return vh

    print('%s tile (%d,%d): %d interior lanes, body covers %d columns'
          % (name, tv, th, len(lanes), bc))
    for how in ('div', 'recip', 'nr0', 'nr', 'nr2'):
        got = plane(how, False)
        s = sum(1 for r_, c_ in lanes if bits(got[r_ * W + c_]) != bits(ship[r_ * W + c_]))
        print('  uniform %-6s %6d of %d differ' % (how, s, len(lanes)))
    for how in ('recip', 'nr', 'nr2'):
        got = plane(how, True)
        s = sum(1 for r_, c_ in lanes if bits(got[r_ * W + c_]) != bits(ship[r_ * W + c_]))
        print('  body %-4s tail div  %6d of %d differ' % (how, s, len(lanes)))


main()
