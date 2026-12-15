"""Solve step 2 (`rcd.c:221-231`) per column class, on the shipped build's own planes.

Step 2 reads only `cfa` and writes only `lpf` (`= PQ_Dir`), and `cref/stages.py` reports `cfa` as
bit-exact and `lpf` as 100 lanes off over one tile. So the statement can be solved in isolation:
for every column, which of the 75 associations of its two four-tap rings and the final sum
reproduces the shipped `lpf` bit for bit?

A grouping that fails on any lane of a column class cannot be that class's expression, so the
classes are read off by exclusion rather than by ambiguity. `cref/probe/stagesolve.py` counts
ambiguity only, which is why it looked unsolvable.

    python cref/probe/solve2.py <fixture> [tile_v] [tile_h]
"""

import itertools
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


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def mul(a, b):
    return f32(a * b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


# Every pairing of four taps: which pair is summed first, then the two pairs.
PAIRINGS = {
    'ab+cd': (0, 1, 2, 3),
    'ac+bd': (0, 2, 1, 3),
    'ad+bc': (0, 3, 1, 2),
}
# Every way to combine `far`, `near` and `c0` into one three-term sum: the source writes `c0`
# first, gcc's scalar tail puts it last, and the vector body may split it into either.
OUTER = {
    '(f+n)+c': lambda f, n, c: add(add(f, n), c),
    '(n+f)+c': lambda f, n, c: add(add(n, f), c),
    'c+(f+n)': lambda f, n, c: add(c, add(f, n)),
    '(f+c)+n': lambda f, n, c: add(add(f, c), n),
    '(n+c)+f': lambda f, n, c: add(add(n, c), f),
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

    outdir = os.path.join(D, 'solve2')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])
    cfa = load(os.path.join(outdir, 'cfa.f32'))
    lpf = load(os.path.join(outdir, 'lpf.f32'))
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    # far taps in the source's order: -w1-1, -w1+1, +w1-1, +w1+1
    # near taps:                     -w1,   +w1,   -1,    +1
    classes = {}
    for row in range(2, max(tile_rows - 2, 0)):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        for col in range(start, max(tile_cols - 2, 0), 2):
            far = [cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1], cfa[indx + W + 1]]
            near = [cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1]]
            c0 = cfa[indx]
            want = bits(lpf[lp])
            off = (col - start) & 7
            bad = classes.setdefault(off, Counter())
            for fk, fo in PAIRINGS.items():
                fs = add(add(far[fo[0]], far[fo[1]]), add(far[fo[2]], far[fo[3]]))
                fv = mul(fs, f32(0.25))
                for nk, no in PAIRINGS.items():
                    ns = add(add(near[no[0]], near[no[1]]), add(near[no[2]], near[no[3]]))
                    nv = mul(ns, f32(0.5))
                    for ok, of in OUTER.items():
                        if bits(of(fv, nv, c0)) != want:
                            bad['%s %s %s' % (fk, nk, ok)] += 1
            bad['__lanes__'] += 0
            indx += 2
            lp += 1

    print('%s tile (%d,%d) %dx%d' % (name, tv, th, tile_rows, tile_cols))
    allexpr = ['%s %s %s' % (f, n, o) for f in PAIRINGS for n in PAIRINGS for o in OUTER]
    for off in sorted(classes):
        bad = classes[off]
        ok = [e for e in allexpr if bad[e] == 0]
        worst = min((bad[e], e) for e in allexpr)
        print('  (col-start)&7 == %d: %d candidates explain every lane; least-bad %d for %s'
              % (off, len(ok), worst[0], worst[1]))
        for e in ok[:6]:
            print('      %s' % e)

    # The port's own expression, per lane: which ones fail, and where?
    print('  the port\'s expression (ab+cd ab+cd f+n), failing lanes:')
    tally = Counter()
    for row in range(2, max(tile_rows - 2, 0)):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        for col in range(start, max(tile_cols - 2, 0), 2):
            far = [cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1], cfa[indx + W + 1]]
            near = [cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1]]
            fs = add(add(far[0], far[1]), add(far[2], far[3]))
            ns = add(add(near[0], near[1]), add(near[2], near[3]))
            got = add(add(mul(fs, f32(0.25)), mul(ns, f32(0.5))), cfa[indx])
            if bits(got) != bits(lpf[lp]):
                tally[(col - start) & 3] += 1
            indx += 2
            lp += 1
    print('    %s' % dict(tally))


main()
