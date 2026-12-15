"""Which lanes of `VH_Dir` differ, in a form that says whether the lane map is wrong.

The port and the shipped build both write `VH_Dir`; the shipped one also dumps it
(`cref/tracepatch.py`), and step 1.2 reads only `cfa`, which is bit-exact. So a differing lane is
one of four things:

- the horizontal seven-tap tree at that column (the lane map),
- `V_Stat`'s or `H_Stat`'s three-term grouping,
- the ratio's denominator,
- a `bufferV` row that was not written the same way.

Which one it is shows in *where* the lanes are: a lane-map error repeats on one `(col - 3) & 3`
class in every row, a grouping error spreads over all classes but only where cancellation bites,
and a `bufferV` error repeats per row index. This prints all three distributions.

    python cref/probe/vhwhere.py <fixture> [tile_v] [tile_h]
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


def bits(x):
    return struct.pack('<f', x)


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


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

    dirs = [os.path.join(D, 'vh_ship'), os.path.join(D, 'vh_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s: %s' % (os.path.basename(exe), r.stderr.decode()[:200]))
    a = load(os.path.join(dirs[0], 'vh.f32'))
    b = load(os.path.join(dirs[1], 'vh.f32'))

    by_off3 = Counter()
    by_off7 = Counter()
    by_row = Counter()
    by_col = Counter()
    lanes = Counter()
    for row in range(4, W - 4):
        for col in range(4, W - 4):
            k = row * W + col
            lanes[(col - 4) & 3] += 1
            if bits(a[k]) == bits(b[k]):
                continue
            by_off3[(col - 4) & 3] += 1
            by_off7[(col - 4) & 7] += 1
            by_row[row] += 1
            by_col[col] += 1
    total = sum(by_off3.values())
    print('%s tile (%d,%d): %d of %d interior vh lanes differ' % (name, tv, th, total, len(lanes) and sum(lanes.values())))
    print('  by (col-4)&3: %s' % '  '.join('%d %d/%d' % (k, by_off3[k], lanes[k]) for k in sorted(lanes)))
    print('  by (col-4)&7: %s' % '  '.join('%d:%d' % (k, by_off7[k]) for k in sorted(by_off7)))
    rows = Counter(by_row.values())
    print('  per-row counts: %s' % ' '.join('%dx%d' % (n, c) for n, c in sorted(rows.items())))
    cols = Counter(by_col.values())
    print('  per-column counts: %s' % ' '.join('%dx%d' % (n, c) for n, c in sorted(cols.items())))
    first = sorted(by_row)[:6]
    if first:
        print('  first differing rows: %s' % first)
        for row in first[:3]:
            cols_here = [c for c in range(4, W - 4) if bits(a[row * W + c]) != bits(b[row * W + c])]
            print('    row %3d: cols %s' % (row, cols_here[:20]))


main()
