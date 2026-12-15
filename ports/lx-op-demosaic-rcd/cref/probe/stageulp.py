"""The ULP spread of the two hot statements, on a real capture and on a synthetic one.

`cref/stagetable.py` attributes the residual per stage and finds it concentrated in `VH_Dir`
(step 1.2) and `PQ_Dir` (step 4.1) - 41 % of each plane's lanes. This measures how big those
differences are, which separates "a different expression" (a few ULP) from "a different input"
(large). It also tallies per lane class, so a structural error would show as one class carrying
all of it.

    python cref/probe/stageulp.py <fixture> [tile_v] [tile_h]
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
SHIP = os.path.join(D, 'trace_ship.exe')
W = 112


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    return abs(struct.unpack('<i', struct.pack('<f', a))[0]
               - struct.unpack('<i', struct.pack('<f', b))[0])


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

    dirs = [os.path.join(D, 'ulp_ship'), os.path.join(D, 'ulp_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed' % os.path.basename(exe))

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    for stage in ('vh', 'pq'):
        a = load(os.path.join(dirs[0], stage + '.f32'))
        b = load(os.path.join(dirs[1], stage + '.f32'))
        hist = Counter()
        bycls = Counter()
        lanes = Counter()
        for row in range(W):
            for col in range(W):
                if stage == 'vh':
                    if not (4 <= row < W - 4 and 4 <= col < W - 4):
                        continue
                    k = row * W + col
                else:
                    if not (4 <= row < W - 4):
                        continue
                    start = 4 + (FC(row, 0) & 1)
                    if col < start or col >= W - 4 or (col - start) % 2:
                        continue
                    k = (row * W + col) // 2
                if k >= len(a) or k >= len(b):
                    continue
                lanes[(col - 4) & 3] += 1
                if struct.pack('<f', a[k]) == struct.pack('<f', b[k]):
                    continue
                u = ulp(a[k], b[k])
                hist[1 if u <= 1 else 2 if u <= 2 else 4 if u <= 4 else 8 if u <= 8 else 99] += 1
                bycls[(col - 4) & 3] += 1
        tot = sum(hist.values())
        print('%s %s: %d differ of %d' % (name[:40], stage, tot, sum(lanes.values())))
        print('   ulp <=1:%d  <=2:%d  <=4:%d  <=8:%d  >8:%d'
              % (hist[1], hist[2], hist[4], hist[8], hist[99]))
        print('   by (col-4)&3: %s' % '  '.join(
            '%d %d/%d' % (k, bycls[k], lanes[k]) for k in sorted(lanes)))


main()
