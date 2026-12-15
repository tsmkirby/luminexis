"""Which association does the shipped build use for step 4.1, lane by lane?

`cref/probe/pqsolve.py` holds every grouping of the three-term sums fixed per column class and
still leaves ~4 % of step 4.1's lanes differing. This widens the search per individual lane: if
*no* grouping reproduces a lane's shipped `PQ_Dir` bit for bit, then the statement's shape is not
in the search space (or the input planes are not the ones the shipped build read), which is worth
knowing before more guessing.

Inputs are `cref/trace_ship.exe`'s dumps of the shipped build's own `P_CDiff_Hpf`,
`Q_CDiff_Hpf` and `PQ_Dir`, so this measures step 4.1 alone, with no dependency on any other step.

    python cref/probe/pqsolve2.py <fixture> [tile_v] [tile_h]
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


def load(path, n):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b)[:n])


EPS = f32(1e-10)

# Every grouping of a three-term sum: which pair is added first, then the third.
SUMS = {
    'ab+c': lambda a, b, c: add(add(a, b), c),
    'ac+b': lambda a, b, c: add(add(a, c), b),
    'bc+a': lambda a, b, c: add(add(b, c), a),
    'a+bc': lambda a, b, c: add(a, add(b, c)),
    'b+ac': lambda a, b, c: add(b, add(a, c)),
    'c+ab': lambda a, b, c: add(c, add(a, b)),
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

    sites = []
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        indx2 = indx // 2
        indx3 = (indx - W - 1) // 2
        indx4 = (indx + W - 1) // 2
        for col in range(start, max(tile_cols - 4, 0), 2):
            sites.append((row, col, start, indx2, indx3, indx4))
            indx += 2
            indx2 += 1
            indx3 += 1
            indx4 += 1

    print('%s tile (%d,%d): %d step-4.1 lanes' % (name, tv, th, len(sites)))

    # Per lane: is *any* candidate in the space exact?
    unsolvable = []
    chosen = Counter()
    for site in sites:
        row, col, start, indx2, indx3, indx4 = site
        tap_p = (pcd[indx3], pcd[indx2], pcd[indx4 + 1])
        tap_q = (qcd[indx3 + 1], qcd[indx2], qcd[indx4])
        want = bits(shipped[indx2])
        hits = []
        for pk, pf in SUMS.items():
            ps = max(pf(*tap_p), EPS)
            for qk, qf in SUMS.items():
                qs = max(qf(*tap_q), EPS)
                for den, dv in (('P+Q', add(ps, qs)), ('Q+P', add(qs, ps))):
                    if bits(f32(ps / dv)) == want:
                        hits.append('%s %s %s' % (pk, qk, den))
        if not hits:
            unsolvable.append(site)
        else:
            chosen[(col - start) & 3] += 1

    print('  lanes no candidate explains: %d of %d' % (len(unsolvable), len(sites)))
    if unsolvable:
        rows = Counter(s[0] for s in unsolvable)
        offs = Counter((s[1] - s[2]) & 7 for s in unsolvable)
        print('    by row (first 8): %s' % dict(list(sorted(rows.items()))[:8]))
        print('    by (col-start)&7: %s' % dict(offs))
    print('  lanes some candidate explains, by (col-start)&3: %s' % dict(chosen))


main()
