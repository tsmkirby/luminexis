"""Where the digest residual is now: by row, column and lane, at full resolution.

`cref/probe/pixmap.py` bucket-counts differing lanes by distance from the image edge. This prints
a coarse map instead - a count per 16-row band and per 16-column band - plus the five rows and
columns with the most differing lanes, so a residual that is uniform looks uniform and one that
sits on a particular tile boundary or image border does not.

    python cref/probe/resmap.py <fixture>
    python cref/probe/resmap.py --all          # every fixture the digest gate covers
"""

import json
import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
SHIP = os.path.join(D, 'shipped.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def one(name):
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    a_p = os.path.join(D, 'resmap_port.f32')
    b_p = os.path.join(D, 'resmap_ship.f32')
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler'])]
    subprocess.run([PORT] + args + [a_p, str(rec['method'])], check=True, capture_output=True)
    subprocess.run([SHIP] + args + [b_p, str(rec['method'])], check=True, capture_output=True)
    got = f32s(a_p)
    want = f32s(b_p)
    os.unlink(a_p)
    os.unlink(b_p)

    rows = {}
    cols = {}
    lanes = [0, 0, 0, 0]
    total = 0
    for k in range(min(len(got), len(want))):
        if struct.pack('<f', got[k]) == struct.pack('<f', want[k]):
            continue
        total += 1
        px, lane = divmod(k, 4)
        row, col = divmod(px, bw)
        rows[row] = rows.get(row, 0) + 1
        cols[col] = cols.get(col, 0) + 1
        lanes[lane] += 1
    print('%s  %dx%d  %d differing lanes' % (name, bw, bh, total))
    if not total:
        return
    print('  lanes: %s' % (lanes,))
    top_r = sorted(rows.items(), key=lambda kv: -kv[1])[:8]
    top_c = sorted(cols.items(), key=lambda kv: -kv[1])[:8]
    print('  busiest rows: %s' % ', '.join('%d:%d' % kv for kv in top_r))
    print('  busiest cols: %s' % ', '.join('%d:%d' % kv for kv in top_c))
    print('  first/last row with a difference: %d / %d   (image 0..%d)'
          % (min(rows), max(rows), bh - 1))
    print('  first/last col with a difference: %d / %d   (image 0..%d)'
          % (min(cols), max(cols), bw - 1))


def main():
    if '--all' in sys.argv:
        for name in sorted(TABLE):
            one(name)
    else:
        one(sys.argv[1])


main()
