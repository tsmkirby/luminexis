"""Step 2's tree per *loop iteration*, not per column.

`cref/probe/solve2d.py` reports step 2 by column, but the loop's column parity depends on the row
(`start = 2 + (FC(row,0) & 1)`), so a column key mixes two different positions in the loop. This
keys by the iteration index `k` instead, over every row, which is the index an SLP body's lanes are
a function of.

For each `k` it intersects, over all rows, the set of `(far pairing, near pairing, outer grouping)`
triples that reproduce the shipped `lpf` cell, and prints the runs. A tree change shows up as a run
boundary; a column whose value no triple explains shows as `NONE`, which means the statement is not
a regrouping of these eight taps at all.

    python cref/probe/lpfmap.py <fixture> [tile_v] [tile_h]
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
OUT = os.path.join(D, 'lpfmap')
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


FAR = (-W - 1, -W + 1, W - 1, W + 1)
NEAR = (W, -W, -1, 1)
PAIRS = [((0, 1), (2, 3)), ((0, 2), (1, 3)), ((0, 3), (1, 2))]
OUTER = {
    '(f+n)+c': lambda f, n, c: add(add(f, n), c),
    'f+(n+c)': lambda f, n, c: add(f, add(n, c)),
    'n+(f+c)': lambda f, n, c: add(n, add(f, c)),
    '(n+c)+f': lambda f, n, c: add(add(n, c), f),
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
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])
    cfa = load(os.path.join(OUT, 'cfa.f32'))
    lpf = load(os.path.join(OUT, 'lpf.f32'))

    hits_of = {}
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        k = 0
        for col in range(start, W - 2, 2):
            far = [cfa[indx + t] for t in FAR]
            near = [cfa[indx + t] for t in NEAR]
            c0 = cfa[indx]
            want = bits(lpf[lp])
            hits = set()
            for fi, (fa, fb) in enumerate(PAIRS):
                fs = add(add(far[fa[0]], far[fa[1]]), add(far[fb[0]], far[fb[1]]))
                fv = mul(fs, f32(0.25))
                for ni, (na, nb) in enumerate(PAIRS):
                    ns = add(add(near[na[0]], near[na[1]]), add(near[nb[0]], near[nb[1]]))
                    nv = mul(ns, f32(0.5))
                    for ok, of in OUTER.items():
                        if bits(of(fv, nv, c0)) == want:
                            hits.add((fi, ni, ok))
            hits_of.setdefault(k, []).append((row, col, hits))
            indx += 2
            lp += 1
            k += 1

    print('%s tv %d th %d: step 2 by loop iteration' % (name, tv, th))
    runs = []
    for k in sorted(hits_of):
        common = set.intersection(*[h for _, _, h in hits_of[k]]) if hits_of[k] else set()
        if not common:
            label = 'NONE'
        else:
            f, n, ok = sorted(common)[0]
            label = '%d far=%d near=%d %s' % (len(common), f, n, ok)
        cols = sorted({c for _, c, _ in hits_of[k]})
        if runs and runs[-1][2] == label:
            runs[-1] = (runs[-1][0], k, label, cols)
        else:
            runs.append((k, k, label, cols))
    for a, b, label, cols in runs:
        print('  k %3d..%-3d  cols %-22s %s'
              % (a, b, ','.join(str(c) for c in cols), label))


main()
