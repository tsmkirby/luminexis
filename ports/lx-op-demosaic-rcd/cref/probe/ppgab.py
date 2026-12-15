"""PPG alone: the port's `demosaic_ppg` against the shipped object's, pixel by pixel.

The digest gate's residual is now entirely outside RCD's written ranges - `cref/probe/pixmap.py`
classifies every differing lane as `ppg` - and every one of RCD's twelve stage planes is exact on
every tile, partial ones included (`cref/probe/partile.py`). So the ring PPG owns is where the
difference is, and this isolates it: both drivers can run `demosaic_ppg` on its own
(`dump.exe <..> 0` and `shipped.exe <..> 0`, both with the `margin = 100000` the history's PPG
choice uses), so the two are comparable directly.

It reports the differing lanes by distance from the nearest image edge, which is what decides
whether the difference is pass 1 (the outermost three rows and columns), pass 2's `i == border`
jump, or pass 3's.

    python cref/probe/ppgab.py <fixture> [max-print]
"""

import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
SHIP = os.path.join(D, 'shipped.exe')
import json  # noqa: E402

TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    return abs(struct.unpack('<i', struct.pack('<f', a))[0] -
               struct.unpack('<i', struct.pack('<f', b))[0])


def main():
    name = sys.argv[1]
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 30
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    a_p = os.path.join(D, 'ppgab_port.f32')
    b_p = os.path.join(D, 'ppgab_ship.f32')
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler'])]
    subprocess.run([PORT] + args + [a_p, '0'], check=True, capture_output=True)
    subprocess.run([SHIP] + args + [b_p, '0'], check=True, capture_output=True)
    got = f32s(a_p)
    want = f32s(b_p)
    os.unlink(a_p)
    os.unlink(b_p)

    hist = {}
    shown = 0
    total = 0
    mx = 0
    for k in range(min(len(got), len(want))):
        if struct.pack('<f', got[k]) == struct.pack('<f', want[k]):
            continue
        total += 1
        px, lane = divmod(k, 4)
        row, col = divmod(px, bw)
        edge = min(row, bh - 1 - row, col, bw - 1 - col)
        u = ulp(got[k], want[k])
        mx = max(mx, u)
        key = (min(edge, 6), lane)
        hist[key] = hist.get(key, 0) + 1
        if shown < limit:
            shown += 1
            print('  row %3d col %3d lane %d  edge %d  got %-16r ship %-16r %d ulp'
                  % (row, col, lane, edge, got[k], want[k], u))
    print('%s  %dx%d  PPG: %d of %d lanes differ, max %d ulp'
          % (name, bw, bh, total, min(len(got), len(want)), mx))
    if hist:
        print('  by distance from the nearest edge, and lane:')
        for key in sorted(hist):
            print('    edge %-2s lane %d  %d' % (key[0], key[1], hist[key]))


main()
