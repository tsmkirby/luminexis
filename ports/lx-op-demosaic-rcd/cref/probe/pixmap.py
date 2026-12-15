"""Where, in pixel coordinates, does the port's output differ from the shipped object's?

`cref/regions.py` buckets the differing lanes by tile classification. This prints the coordinates
themselves, with the tile that wrote them and the pixel's distance from every image edge, so a
pattern that the buckets hide - a whole row, a seam, the outermost ring - is visible.

    python cref/probe/pixmap.py <fixture> [max-print]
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
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
SHIP = os.path.join(D, 'shipped.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TILE = 112
BORDER = 10
MARGIN = 9
VALID = TILE - 2 * BORDER


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    return abs(struct.unpack('<i', struct.pack('<f', a))[0] -
               struct.unpack('<i', struct.pack('<f', b))[0])


def main():
    name = sys.argv[1]
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 40
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    ow, oh = rec['output_wh']
    tmp = os.path.join(D, 'pixmap_port.f32')
    want_p = os.path.join(D, 'pixmap_ship.f32')
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler'])]
    subprocess.run([PORT] + args + [tmp, str(rec['method'])], check=True, capture_output=True)
    subprocess.run([SHIP] + args + [want_p, str(rec['method'])], check=True, capture_output=True)
    got = f32s(tmp)
    want = f32s(want_p)
    os.unlink(tmp)
    os.unlink(want_p)

    nv = 1 + (bh - 2 * BORDER - 1) // VALID
    nh = 1 + (bw - 2 * BORDER - 1) // VALID
    # Written ranges per tile axis (rcd.c:369-373).
    def ranges(n, nt):
        out = []
        for t in range(nt):
            s = t * VALID
            e = min(s + TILE, n)
            first = s + (MARGIN if t == 0 else BORDER)
            last = e - (MARGIN if t + 1 == nt else BORDER)
            out.append((first, last))
        return out

    rows = ranges(bh, nv)
    cols = ranges(bw, nh)

    print('%s  %dx%d -> %dx%d, tiles %dx%d' % (name, bw, bh, ow, oh, nv, nh))
    print('  row ranges %s' % (rows,))
    print('  col ranges %s' % (cols,))

    buckets = {}
    shown = 0
    for k in range(min(len(got), len(want))):
        if struct.pack('<f', got[k]) == struct.pack('<f', want[k]):
            continue
        px, lane = divmod(k, 4)
        py, pxx = divmod(px, bw)
        row, col = py, pxx
        tv = min(row // VALID, nv - 1)
        th = min(col // VALID, nh - 1)
        inside = any(a <= row < b for a, b in rows) and any(a <= col < b for a, b in cols)
        edge = min(row, bh - 1 - row, col, bw - 1 - col)
        key = ('rcd' if inside else 'ppg', 'edge=%d' % min(edge, 12))
        buckets[key] = buckets.get(key, 0) + 1
        if shown < limit:
            shown += 1
            print('    row %3d col %3d lane %d  tile %d,%d  %s  edge %2d  got %-14r ship %-14r  %d ulp'
                  % (row, col, lane, tv, th, 'rcd' if inside else 'ppg', edge,
                     got[k], want[k], ulp(got[k], want[k])))
    print()
    for key in sorted(buckets):
        print('  %-4s %-9s %d' % (key[0], key[1], buckets[key]))


main()
