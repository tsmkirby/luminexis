"""Inspect the step-4.1 lanes that no association explains.

`cref/probe/stagesolve.py` finds 224 of 5408 step-4.1 lanes unsolved with the shipped `cfa`,
`P_CDiff_Hpf` and `Q_CDiff_Hpf` planes as inputs, across all 72 associations of the two sums and
the denominator. This prints the numbers for a few of them, plus the ratio the shipped value
implies, which is what distinguishes "another grouping" from "another division".

    python cref/probe/pqinspect.py <fixture> [tile_v] [tile_h] [count]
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
    count = int(sys.argv[4]) if len(sys.argv) > 4 else 6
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

    shown = 0
    bad = 0
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        i2 = indx // 2
        i3 = (indx - W - 1) // 2
        i4 = (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            P = (pcd[i3], pcd[i2], pcd[i4 + 1])
            Q = (qcd[i3 + 1], qcd[i2], qcd[i4])
            ps = max(add(add(P[0], P[1]), P[2]), EPSSQ)
            qs = max(add(add(Q[0], Q[1]), Q[2]), EPSSQ)
            got = f32(ps / add(ps, qs))
            want = pq[i2]
            if bits(got) != bits(want):
                bad += 1
                if shown < count:
                    shown += 1
                    print('[%3d,%3d] i2=%5d off=%d' % (row, col, i2, (col - start) & 7))
                    print('   P taps %r %r %r -> %r' % (P + (ps,)))
                    print('   Q taps %r %r %r -> %r' % (Q + (qs,)))
                    print('   P/(P+Q) = %r   shipped %r' % (got, want))
                    print('   want*(P+Q) = %r   implied P = %r'
                          % (f32(want * add(ps, qs)), f32(want * add(ps, qs))))
                    print('   P/(P+Q) with Q+P den = %r' % f32(ps / add(qs, ps)))
                    print('   P*(1/(P+Q)) = %r' % f32(ps * f32(1.0 / add(ps, qs))))
            i2 += 1
            i3 += 1
            i4 += 1
    print('left-associative differs on %d lanes' % bad)


main()
