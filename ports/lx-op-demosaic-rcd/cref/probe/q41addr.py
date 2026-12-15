"""Does the shipped step 4.1 read its planes at different half-density indices?

`cref/q41all.py` shows that *no* standalone build of the source's statement - plain, shipped flags,
or any of the 108 permutations x associations of its sums - reproduces the shipped `PQ_Dir` from
the shipped build's own bit-exact `P_CDiff_Hpf`/`Q_CDiff_Hpf`. Since the shipped build must be
computing that plane from those planes, the one thing left that a regrouping cannot cover is the
*addressing*: `indx3 = (indx - w1 - 1) / 2` and `indx4 = (indx + w1 - 1) / 2` are truncating
integer divisions, and a vectorised loop that strength-reduces them to one cursor plus a constant
offset would read different cells wherever the truncation does not line up.

So: search a constant offset on each of the three read cursors, over the shipped planes, and see
whether one combination reproduces every lane.

    python cref/probe/q41addr.py <fixture> [tile_v] [tile_h]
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
OUT = os.path.join(D, 'q41addr')
W = 112


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', x)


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
    bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    if os.path.isdir(OUT):
        for f in os.listdir(OUT):
            os.unlink(os.path.join(OUT, f))
    os.makedirs(OUT, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), OUT, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed')
    P = load(os.path.join(OUT, 'pcd.f32'))
    Q = load(os.path.join(OUT, 'qcd.f32'))
    pq = load(os.path.join(OUT, 'pq.f32'))

    lanes = []
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        i2, i3, i4 = indx // 2, (indx - W - 1) // 2, (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            lanes.append((i2, i3, i4))
            i2 += 1
            i3 += 1
            i4 += 1

    def score(dp, dq):
        bad = 0
        for i2, i3, i4 in lanes:
            ps = max(add(add(P[i3 + dp[0]], P[i2 + dp[1]]), P[i4 + 1 + dp[2]]), EPSSQ)
            qs = max(add(add(Q[i3 + 1 + dq[0]], Q[i2 + dq[1]]), Q[i4 + dq[2]]), EPSSQ)
            if bits(f32(ps / add(ps, qs))) != bits(pq[i2]):
                bad += 1
        return bad

    print('%s: %d lanes' % (name, len(lanes)))
    res = []
    for dp in itertools.product((-1, 0, 1), repeat=3):
        for dq in itertools.product((-1, 0, 1), repeat=3):
            res.append((score(dp, dq), dp, dq))
    res.sort()
    for bad, dp, dq in res[:8]:
        print('  dP=%s dQ=%s   %5d differ of %d' % (dp, dq, bad, len(lanes)))


main()
