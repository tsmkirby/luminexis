"""Solve step 4.1's associations per column from the shipped `P_CDiff_Hpf`/`Q_CDiff_Hpf`/`PQ_Dir` planes.

Step 4.1 (`rcd.c:279-287`) reads only `P_CDiff_Hpf` and `Q_CDiff_Hpf` and writes only `PQ_Dir`, all
three of which `cref/trace_ship.exe` dumps from the shipped build (`tracepatch.py` instruments that
step). So the shipped build answers the question directly: for each half-density index, which
association of `P_Stat`, `Q_Stat` and the denominator reproduces the shipped `PQ_Dir` bit for bit.

`cref/probe/forest.py --raw --bb 82/88/90` shows the trees are *not* one shape:

```text
bb 82  body (one iteration per two columns)   P = P4 + (P2 + P3)   Q = (Q? + Q?) + Q?
bb 88  vector-2 epilogue                      P = P4 + (P2 + P3)   Q = (Q4 + Q2) + Q3+1
bb 90  scalar peeled iteration                P = P4 + (P2 + P3)   Q = (Q2 + Q4+1) + Q4
```

The port writes both sums left-associatively (`(P3 + P2) + P4`, `(Q3+1 + Q2) + Q4`), which is a
third shape again. This script prints the measured map instead of a reading of it.

    python cref/probe/pqsolve.py <fixture> [tile_v] [tile_h]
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
VALID = 92


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def div(a, b):
    return f32(a / b)


def load(path, n):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b)[:n])


EPS = f32(1e-10)

# Every grouping of a three-term sum, keyed by which term is added last.
SUMS = {
    '((a+b)+c)': lambda a, b, c: add(add(a, b), c),
    '(a+(b+c))': lambda a, b, c: add(a, add(b, c)),
    '((a+c)+b)': lambda a, b, c: add(add(a, c), b),
}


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

    outdir = os.path.join(D, 'vhtrace')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])

    half = W * W // 2
    pcd = load(os.path.join(outdir, 'pcd.f32'), half)
    qcd = load(os.path.join(outdir, 'qcd.f32'), half)
    shipped = load(os.path.join(outdir, 'pq.f32'), half)

    row_start, col_start = tv * VALID, th * VALID
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    # Step 4.1's own loop, exactly as the source indexes it.
    sites = []
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        indx2 = indx // 2
        indx3 = (indx - W - 1) // 2
        indx4 = (indx + W - 1) // 2
        for col in range(start, max(tile_cols - 4, 0), 2):
            sites.append((row, col, indx2, indx3, indx4))
            indx += 2
            indx2 += 1
            indx3 += 1
            indx4 += 1

    def solve(site, pkey, qkey, den):
        row, col, indx2, indx3, indx4 = site
        ps = SUMS[pkey](pcd[indx3], pcd[indx2], pcd[indx4 + 1])
        qs = SUMS[qkey](qcd[indx3 + 1], qcd[indx2], qcd[indx4])
        pst = max(ps, EPS)
        qst = max(qs, EPS)
        v = div(pst, add(pst, qst) if den == 'P+Q' else add(qst, pst))
        return bits(v) == bits(shipped[indx2])

    print('%s tile (%d,%d): %d step-4.1 lanes' % (name, tv, th, len(sites)))

    # Which single combination reproduces the most lanes, and is it all of them?
    best = []
    for pkey in SUMS:
        for qkey in SUMS:
            for den in ('P+Q', 'Q+P'):
                n = sum(1 for s in sites if solve(s, pkey, qkey, den))
                best.append((len(sites) - n, pkey, qkey, den))
    best.sort()
    print('  whole-plane candidates (differ):')
    for d, pk, qk, den in best[:6]:
        print('    P=%-11s Q=%-11s den=%-3s  %6d' % (pk, qk, den, d))

    # Per column class, holding the best global combination's denominator.
    _, bp, bq, bden = best[0]
    print('  per column (col - start) & 7, best single shape over that class:')
    classes = {}
    for s in sites:
        start = 4 + (FC(s[0], 0) & 1)
        classes.setdefault((s[1] - start) & 7, []).append(s)
    mapping = {}
    for k in sorted(classes):
        tally = Counter()
        for pkey in SUMS:
            for qkey in SUMS:
                n = sum(1 for s in classes[k] if solve(s, pkey, qkey, bden))
                tally[(pkey, qkey)] = n
        top = tally.most_common(2)
        mapping[k] = top[0][0]
        print('    %-2d %-40s %5d of %5d%s' % (
            k, '%s %s' % top[0][0], top[0][1], len(classes[k]),
            '   next %s %s %d' % (top[1][0][0], top[1][0][1], top[1][1]) if len(top) > 1 else ''))
    misses = sum(len(classes[k]) - sum(1 for s in classes[k]
                                       if solve(s, mapping[k][0], mapping[k][1], bden))
                 for k in classes)
    print('  lane-keyed by (col-start)&7 with den=%s: %d of %d differ'
          % (bden, misses, len(sites)))


main()
