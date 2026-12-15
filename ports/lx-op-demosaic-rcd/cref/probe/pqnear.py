"""For the step-4.1 lanes no grouping explains, which operand is different?

`cref/probe/stagesolve.py` enumerates all 72 associations of `P_Stat`, `Q_Stat` and the
denominator, using the shipped build's own `P_CDiff_Hpf` and `Q_CDiff_Hpf` planes as inputs, and
224 of 5,408 lanes still have no explanation. The printed cases show why the grouping cannot be
the whole story: three taps of ~1e-26 sum to ~1e-25, `fmaxf(epssq, ...)` then yields exactly
`1e-10f`, and the shipped ratio is *smaller* than `1e-10f / (1e-10f + Q)` - i.e. the shipped
numerator is one float below `1e-10f`.

So this searches a neighbourhood of the two operands instead: for each unexplained lane, which
pair `(P', Q')` within a few ULP of the computed `(P, Q)` reproduces the shipped ratio exactly?

    python cref/probe/pqnear.py <fixture> [tile_v] [tile_h]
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


def step(x, n):
    """`x` moved `n` representable floats towards +inf."""
    i = struct.unpack('<i', struct.pack('<f', x))[0]
    if x >= 0:
        i += n
    else:
        i += n
    return struct.unpack('<f', struct.pack('<i', i))[0]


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

    explains = Counter()
    unexplained = 0
    total = 0
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        i2 = indx // 2
        i3 = (indx - W - 1) // 2
        i4 = (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            total += 1
            want = bits(pq[i2])
            ps = max(add(add(pcd[i3], pcd[i2]), pcd[i4 + 1]), EPSSQ)
            qs = max(add(add(qcd[i3 + 1], qcd[i2]), qcd[i4]), EPSSQ)
            hit = None
            for dp in (-2, -1, 0, 1, 2):
                pv = step(ps, dp) if dp else ps
                for dq in (-2, -1, 0, 1, 2):
                    qv = step(qs, dq) if dq else qs
                    if bits(f32(pv / add(pv, qv))) == want:
                        hit = (dp, dq)
                        break
                if hit:
                    break
            if hit is None:
                unexplained += 1
            else:
                explains[hit] += 1
            i2 += 1
            i3 += 1
            i4 += 1
    print('%s: %d lanes, %d unexplained by a 2-ulp operand move' % (name, total, unexplained))
    for k, n in explains.most_common(10):
        print('  dP=%+d dQ=%+d   %6d' % (k[0], k[1], n))


main()
