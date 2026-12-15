"""Is the division lane-dependent too? `rcpps` in the SLP body, `divss` in the scalar tail.

`cref/probe/vh1.py` shows the port's `VH_Dir` groupings are the best of the 18 combinations and
`cref/probe/vhsearch.py` shows the tail trees and body boundary do not move the 318 differing
lanes either. Every remaining candidate is a regrouping, and all of them are exhausted - so the
last operation is the one to look at: the division.

`-ffast-math` implies `-freciprocal-math`, and P4-30 §3 recorded four `rcpps` (packed reciprocal
approximations) inside `rcd_demosaic._omp_fn.0` beside scalar `divss`. If the vector body divides
by `rcpps` with Newton-Raphson refinement while the scalar tail divides with `divss`, the two are
not bit-identical and the ratio is lane-dependent for exactly the reason the high pass is.

This measures, on each of `VH_Dir`, `lpf` and `PQ_Dir`, how many lanes each division form
reproduces - division everywhere, reciprocal everywhere, and the body/tail split.

    python cref/probe/vhdiv.py <fixture> [tile_v] [tile_h]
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
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
W = 112
W1, W2, W3 = W, 2 * W, 3 * W
EPSSQ = struct.unpack('<f', struct.pack('<f', 1e-10))[0]


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def mul(a, b):
    return f32(a * b)


def div(a, b):
    return f32(a / b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


def nr(d, steps):
    """`rcpps` followed by `steps` Newton-Raphson refinements, in f32."""
    # `rcpps` is a 12-bit estimate: model it as 1/d rounded to 12 significant bits.
    if d == 0.0:
        return float('inf')
    r = f32(1.0 / d)
    # keep 12 bits of mantissa
    i = struct.unpack('<I', struct.pack('<f', r))[0]
    i &= 0xFFFFF000
    r = struct.unpack('<f', struct.pack('<I', i))[0]
    for _ in range(steps):
        r = f32(r * f32(2.0 - f32(d * r)))
    return r


FORMS = {
    'div': lambda a, d: div(a, d),
    'recip': lambda a, d: mul(a, f32(1.0 / d)),
    'rcp0': lambda a, d: mul(a, nr(d, 0)),
    'rcp1': lambda a, d: mul(a, nr(d, 1)),
    'rcp2': lambda a, d: mul(a, nr(d, 2)),
}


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

    d = os.path.join(D, 'vhdiv')
    os.makedirs(d, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), d, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed')

    # ---- `VH_Dir`: the port's own tree map for `bufferH`, then each division form.
    cfa = load(os.path.join(d, 'cfa.f32'))
    ship_vh = load(os.path.join(d, 'vh.f32'))
    A3, A6 = f32(3.0), f32(6.0)

    def hp7(a3, a1, b1, b3, a2, b2, a0):
        return add(f32(f32(a3 + b3) - b1), f32(f32(f32(a0 * A6) - a1) - f32(f32(a2 + b2) * A3)))

    lanes = [('div', 0)] * 0
    hits = Counter()
    total = 0
    for row in range(4, tile_rows - 4):
        for col in range(4, tile_cols - 4):
            total += 1
            i = row * W + col
            vs = []
            for drow in (-1, 0, 1):
                j = i + drow * W
                v = hp7(cfa[j - W3], cfa[j - W1], cfa[j + W1], cfa[j + W3],
                        cfa[j - W2], cfa[j + W2], cfa[j])
                vs.append(mul(v, v))
            v_stat = max(add(vs[2], add(vs[1], vs[0])), EPSSQ)
            hs = []
            for k in range(3):
                j = i - k
                v = hp7(cfa[j - 3], cfa[j - 1], cfa[j + 1], cfa[j + 3],
                        cfa[j - 2], cfa[j + 2], cfa[j])
                hs.append(mul(v, v))
            h_stat = max(add(hs[0], add(hs[1], hs[2])), EPSSQ)
            den = add(v_stat, h_stat)
            want = bits(ship_vh[i])
            ok = tuple(k for k, f in FORMS.items() if bits(f(v_stat, den)) == want)
            hits[ok if ok else ('none',)] += 1
    print('%s: vh, %d lanes' % (name, total))
    for k, n in hits.most_common(8):
        print('  %-40s %6d' % (','.join(k), n))


main()
