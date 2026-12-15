"""Is the port's `PQ_Dir` self-consistent with its own `P_CDiff_Hpf`/`Q_CDiff_Hpf`?

There is an apparent contradiction in the stage table. `PQ_Dir` (step 4.1) reads only
`P_CDiff_Hpf` and `Q_CDiff_Hpf` (step 4.0), and both of those planes are bit-exact against the
shipped build on every lane. Yet the port's `PQ_Dir` differs from the shipped one on 41 % of
lanes, while `cref/probe/q41.c` - the *source's own* step 4.1, same flags, fed the shipped
build's exact planes - differs on only 4.6 %.

If those two statements are both true, the port's step 4.1 is not computing the source's
expression from the planes it has, and the difference is not arithmetic at all. So: recompute
step 4.1 in Python from the **port's** planes, compare with the **port's** `PQ_Dir`, and say
whether the port agrees with itself.

    python cref/probe/pqself.py <fixture> [tile_v] [tile_h]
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
SHIP = os.path.join(D, 'trace_ship.exe')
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

    dirs = [os.path.join(D, 'pqs_ship'), os.path.join(D, 'pqs_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed' % os.path.basename(exe))

    for side, d in (('shipped', dirs[0]), ('port', dirs[1])):
        P = load(os.path.join(d, 'pcd.f32'))
        Q = load(os.path.join(d, 'qcd.f32'))
        got = load(os.path.join(d, 'pq.f32'))
        differ = 0
        lanes = 0
        outside = 0
        for row in range(4, W - 4):
            start = 4 + (FC(row, 0) & 1)
            indx = row * W + start
            i2, i3, i4 = indx // 2, (indx - W - 1) // 2, (indx + W - 1) // 2
            for col in range(start, W - 4, 2):
                lanes += 1
                # does the step read a cell outside what step 4.0 wrote in this tile?
                if not (3 <= (indx - W - 1) // W < W - 3) or not (3 <= (indx + W - 1) // W < W - 3):
                    outside += 1
                ps = max(add(add(P[i3], P[i2]), P[i4 + 1]), EPSSQ)
                qs = max(add(add(Q[i3 + 1], Q[i2]), Q[i4]), EPSSQ)
                if bits(f32(ps / add(ps, qs))) != bits(got[i2]):
                    differ += 1
                indx += 2
                i2 += 1
                i3 += 1
                i4 += 1
        print('%s: source expression over its own planes reproduces %d of %d lanes (%d differ)'
              % (side, lanes - differ, lanes, differ))
        print('        of which %d reads fall outside the rows step 4.0 writes' % outside)


main()
