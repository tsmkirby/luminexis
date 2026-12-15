"""Which columns of step 2 survive every pairing? That says whether it is lane-keyed too.

`cref/probe/solve2c.c` enumerates all 54 combinations of step 2's ring pairings, outer grouping and
scale order, and 88 lanes of 5,832 on `canon_r6` are reproduced by none of them - the same signature
step 4.1 had before `rcpss`, where the answer was a lane-dependent operation rather than a tree.
Step 2 has no division, so if the lanes are lane-keyed the axis has to be the SLP body's: the
vectorised part of the loop gets one association and the peeled tail another.

This reports, per column, whether every row of that column is reproduced, and prints the map.

    python cref/probe/solve2d.py <fixture> [tile_v] [tile_h]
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
OUT = os.path.join(D, 'solve2d')
W = 112


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', x)


def add(a, b):
    return f32(a + b)


def mul(a, b):
    return f32(a * b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


PAIR = [[(0, 1), (2, 3)], [(0, 2), (1, 3)], [(0, 3), (1, 2)]]
OUTER = {
    '(f+n)+c': lambda f, n, c: add(add(f, n), c),
    'f+(n+c)': lambda f, n, c: add(f, add(n, c)),
    'n+(f+c)': lambda f, n, c: add(n, add(f, c)),
}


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
    cfa = load(os.path.join(OUT, 'cfa.f32'))
    lpf = load(os.path.join(OUT, 'lpf.f32'))

    # Per column position in the loop, which combination explains every row.
    rows_of = {}
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        for col in range(start, W - 2, 2):
            far = [cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1], cfa[indx + W + 1]]
            near = [cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1]]
            c0 = cfa[indx]
            want = bits(lpf[lp])
            hits = set()
            for pf in range(3):
                fs = add(add(far[PAIR[pf][0][0]], far[PAIR[pf][0][1]]),
                         add(far[PAIR[pf][1][0]], far[PAIR[pf][1][1]]))
                for pn in range(3):
                    ns = add(add(near[PAIR[pn][0][0]], near[PAIR[pn][0][1]]),
                             add(near[PAIR[pn][1][0]], near[PAIR[pn][1][1]]))
                    fv, nv = mul(fs, f32(0.25)), mul(ns, f32(0.5))
                    for ok, of in OUTER.items():
                        if bits(of(fv, nv, c0)) == want:
                            hits.add((pf, pn, ok))
            rows_of.setdefault(col, []).append(hits)
            indx += 2
            lp += 1

    print('%s: step 2 by column' % name)
    runs = []
    for col in sorted(rows_of):
        common = set.intersection(*rows_of[col]) if rows_of[col] else set()
        if not common:
            label = 'NONE'
        else:
            first = sorted(common)[0]
            label = '%d->%s' % (len(common), '%d/%d/%s' % (first[0], first[1], first[2]))
        if runs and runs[-1][2] == label:
            runs[-1] = (runs[-1][0], col, label)
        else:
            runs.append((col, col, label))
    for a, b, label in runs:
        print('  col %3d..%-3d  %s' % (a, b, label))


main()
