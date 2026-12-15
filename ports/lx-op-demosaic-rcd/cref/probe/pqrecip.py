"""Is the shipped step-4.1 ratio a reciprocal rather than a division?

`cref/probe/stagesolve.py` leaves 224 of 5,408 step-4.1 lanes with no grouping that reproduces
them, and `cref/probe/pqinspect.py` shows they share one signature: the computed numerator is
exactly `epssq`, and the shipped ratio is exactly one ULP *below* the correctly-rounded quotient
of the same operands. A reassociation cannot do that - it only moves the sums - but
`-freciprocal-math` can: `a / d` becomes `a * (1/d)`, and the reciprocal's own rounding moves the
product by one ULP.

This measures on the traced planes how many lanes each form reproduces exactly:

    div     a / b          the source's expression
    recip   a * (1/b)      `-freciprocal-math`
    recip2  a * (1/b) where b is the swapped sum
    div-sw  a / (b_swapped)

    python cref/probe/pqrecip.py <fixture> [tile_v] [tile_h]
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


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


EPSSQ = f32(1e-10)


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

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    outdir = os.path.join(D, 'stateship')
    subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                    hex(filt), repr(scaler), outdir, str(tv), str(th)], check=True,
                   capture_output=True)
    pcd = load(os.path.join(outdir, 'pcd.f32'))
    qcd = load(os.path.join(outdir, 'qcd.f32'))
    pq = load(os.path.join(outdir, 'pq.f32'))

    tally = Counter()
    total = 0
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        i2, i3, i4 = indx // 2, (indx - W - 1) // 2, (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            total += 1
            ps = max(add(add(pcd[i3], pcd[i2]), pcd[i4 + 1]), EPSSQ)
            qs = max(add(add(qcd[i3 + 1], qcd[i2]), qcd[i4]), EPSSQ)
            d1 = add(ps, qs)
            d2 = add(qs, ps)
            want = bits(pq[i2])
            forms = {
                'div': f32(ps / d1),
                'div-sw': f32(ps / d2),
                'recip': f32(ps * f32(1.0 / d1)),
                'recip-sw': f32(ps * f32(1.0 / d2)),
            }
            ok = tuple(k for k, v in forms.items() if bits(v) == want)
            tally[ok if ok else ('none',)] += 1
            i2 += 1
            i3 += 1
            i4 += 1
    print('%s: %d lanes' % (name, total))
    for k, n in tally.most_common(10):
        print('  %-44s %6d' % (','.join(k), n))


main()
