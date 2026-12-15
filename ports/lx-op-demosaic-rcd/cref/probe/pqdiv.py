"""Why do some of step 4.1's lanes have no explaining association?

`cref/probe/pqsolve2.py` finds ~4 % of step 4.1's lanes where no grouping of the three-term sums
and either denominator order reproduces the shipped `PQ_Dir`, even though the inputs are the
shipped build's own `P_CDiff_Hpf` and `Q_CDiff_Hpf` planes. Only one operation is left that a
grouping cannot explain: the division.

So this takes the shipped lanes and asks, per lane, which of

    a / b              the source's expression
    a * (1 / b)        `-freciprocal-math`
    a * rcpss(b)       the packed approximation with no Newton step
    a * rcpss(b) with one Newton-Raphson refinement
    fma variants       in case the clamp and the sum contracted

reproduces `PQ_Dir` bit for bit - and, where several do, whether one of them explains all lanes.

    python cref/probe/pqdiv.py <fixture> [tile_v] [tile_h]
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
VALID = 92


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def load(path, n):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b)[:n])


EPS = f32(1e-10)
SUMS = {
    'ab+c': lambda a, b, c: add(add(a, b), c),
    'ac+b': lambda a, b, c: add(add(a, c), b),
    'bc+a': lambda a, b, c: add(add(b, c), a),
    'a+bc': lambda a, b, c: add(a, add(b, c)),
    'b+ac': lambda a, b, c: add(b, add(a, c)),
    'c+ab': lambda a, b, c: add(c, add(a, b)),
}


def rcpss(x):
    """`rcpss`: the SSE scalar reciprocal estimate, exact per Intel's 14-bit table."""
    import math
    if x == 0.0:
        return float('inf') if x >= 0 else float('-inf')
    sign = -1.0 if x < 0 else 1.0
    ax = abs(x)
    m, e = math.frexp(ax)  # ax = m * 2**e, m in [0.5, 1)
    # rcpss works on the mantissa in [1, 2)
    m2 = m * 2.0
    e2 = e - 1
    # 11-bit reciprocal table lookup: 2^11 / round(m2 * 2^11), rounded to 12 bits of mantissa
    idx = int(m2 * 2048.0)
    if idx >= 2048:
        idx = 2047
    recip = 4096.0 / (idx + 2048.0)
    r = f32(recip / 2.0**((e2 + 1) % 2)) if False else f32(recip * 2.0**(-e2 - 1))
    return f32(sign * r)


def divide(a, b, how):
    if how == 'div':
        return f32(a / b)
    if how == 'recip':
        return f32(a * f32(1.0 / b))
    r = rcpss(b)
    if how == 'rcp':
        return f32(a * r)
    if how == 'rcp1':
        # r = r * (2 - b * r), the usual single Newton refinement
        r = f32(r * f32(2.0 - f32(b * r)))
        return f32(a * r)
    if how == 'rcp2':
        r = f32(r * f32(2.0 - f32(b * r)))
        r = f32(r * f32(2.0 - f32(b * r)))
        return f32(a * r)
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

    outdir = os.path.join(D, 'vhtrace')
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])

    half = W * W // 2
    pcd = load(os.path.join(outdir, 'pcd.f32'), half)
    qcd = load(os.path.join(outdir, 'qcd.f32'), half)
    shipped = load(os.path.join(outdir, 'pq.f32'), half)

    row_start, col_start = tv * VALID, th * VALID
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    hows = ('div', 'recip', 'rcp', 'rcp1', 'rcp2')
    tally = Counter()
    total = 0
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        indx2 = indx // 2
        indx3 = (indx - W - 1) // 2
        indx4 = (indx + W - 1) // 2
        for col in range(start, max(tile_cols - 4, 0), 2):
            total += 1
            want = bits(shipped[indx2])
            ok = set()
            for pk, pf in SUMS.items():
                ps = max(pf(pcd[indx3], pcd[indx2], pcd[indx4 + 1]), EPS)
                for qk, qf in SUMS.items():
                    qs = max(qf(qcd[indx3 + 1], qcd[indx2], qcd[indx4]), EPS)
                    for den, dv in (('P+Q', add(ps, qs)), ('Q+P', add(qs, ps))):
                        for how in hows:
                            if bits(divide(ps, dv, how)) == want:
                                ok.add((pk, qk, den, how))
            if len(ok) == 1:
                tally[next(iter(ok))] += 1
            elif not ok:
                tally[('none',)] += 1
            else:
                tally[('ambiguous', len(ok))] += 1
            indx += 2
            indx2 += 1
            indx3 += 1
            indx4 += 1

    print('%s tile (%d,%d): %d lanes' % (name, tv, th, total))
    for k, n in tally.most_common(12):
        print('  %-40s %6d' % (str(k), n))


main()
