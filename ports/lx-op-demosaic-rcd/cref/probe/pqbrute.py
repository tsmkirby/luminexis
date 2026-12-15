"""For the step-4.1 lanes nothing explains, which taps and which ratio *do*?

`cref/probe/stagesolve.py` tries all 72 associations of `P[indx3] + P[indx2] + P[indx4+1]`,
`Q[indx3+1] + Q[indx2] + Q[indx4]` and `P/(P+Q)`, on the shipped build's own `P_CDiff_Hpf` and
`Q_CDiff_Hpf` planes, and 224 of 5,408 lanes have no explanation. Either the readings of the
indices are wrong or the ratio is not that one, and a broad search says which.

For each unexplained lane this searches every half-density offset in a window around the three
indices for the three `P` taps and the three `Q` taps, with both denominator orders, and prints
the combinations that hit the shipped `PQ_Dir` exactly. A hit at an index other than the source's
means the trace's plane and the statement's reads are not aligned; a hit with no index at all
means the operation itself differs.

    python cref/probe/pqbrute.py <fixture> [tile_v] [tile_h]
"""

import json
import os
import re
import struct
import subprocess
import sys
import itertools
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

    # The lanes the source's own reading does not explain.
    bad = []
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        i2, i3, i4 = indx // 2, (indx - W - 1) // 2, (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            ps = max(add(add(pcd[i3], pcd[i2]), pcd[i4 + 1]), EPSSQ)
            qs = max(add(add(qcd[i3 + 1], qcd[i2]), qcd[i4]), EPSSQ)
            if bits(f32(ps / add(ps, qs))) != bits(pq[i2]):
                bad.append((row, col, i2, i3, i4))
            i2 += 1
            i3 += 1
            i4 += 1
    print('%s: %d unexplained lanes' % (name, len(bad)))

    win = range(-1, 3)
    found = Counter()
    none = 0
    for row, col, i2, i3, i4 in bad[:400]:
        want = bits(pq[i2])
        hit = None
        for dp in itertools.product(win, repeat=3):
            try:
                a = pcd[i2 - 1 + dp[0]]
                b = pcd[i2 - 1 + dp[1]]
                c = pcd[i2 + dp[2]]
            except IndexError:
                continue
            ps = max(add(add(a, b), c), EPSSQ)
            for dq in itertools.product(win, repeat=3):
                try:
                    x = qcd[i2 - 1 + dq[0]]
                    y = qcd[i2 - 1 + dq[1]]
                    z = qcd[i2 + 1 + dq[2]]
                except IndexError:
                    continue
                qs = max(add(add(x, y), z), EPSSQ)
                for den, dv in (('P+Q', add(ps, qs)), ('Q+P', add(qs, ps))):
                    if bits(f32(ps / dv)) == want:
                        hit = (dp, dq, den)
                        break
                if hit:
                    break
            if hit:
                break
        if hit is None:
            none += 1
        else:
            found[hit] += 1
    print('  of the first %d: %d explained by a nearby tap set, %d not'
          % (min(400, len(bad)), sum(found.values()), none))
    for k, n in found.most_common(6):
        print('    dP=%s dQ=%s %s   %d' % (k[0], k[1], k[2], n))


main()
