"""Read `rcd.c:205`'s per-column tree off the shipped build's own `bufferH` plane.

`cref/probe/laneperm.py` searched the 24 permutations of the four SLP trees by end-to-end score, and
`cref/probe/vhtrace.py` tried to solve `VH_Dir` from `cfa` in Python - both are indirect, because
`bufferH` itself was never dumped. `cref/tracepatch.py` now dumps it (one row per iteration of
step 1.2's outer loop), which makes the question direct: for each column of each row, which
association of the seven taps reproduces the shipped `sqrf(...)` bit for bit?

The column's own index is known, so the answer prints as a map over `(col - 3) & 3` and over the
body/tail split - the two things the port currently assumes.

    python cref/probe/hsolve.py <fixture> [tile_v] [tile_h]
"""

import json
import os
import re
import struct
import subprocess
import sys
from collections import Counter, defaultdict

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


def sub(a, b):
    return f32(a - b)


def mul(a, b):
    return f32(a * b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


def trees(m3, m2, m1, c0, p1, p2, p3):
    """The eight associations `cref/probe/forest.py` prints for `rcd.c:205`, plus the source's."""
    three = lambda x: mul(x, f32(3.0))
    six = lambda x: mul(x, f32(6.0))
    return {
        '_949': add(sub(sub(p3, p1), add(m1, three(add(p2, m2)))), add(m3, six(c0))),
        '_2411': add(sub(sub(six(c0), p1), m1), sub(add(m3, p3), three(add(m2, p2)))),
        '_2359': sub(add(six(c0), add(m3, p3)), add(three(add(m2, p2)), add(p1, m1))),
        '_1933': add(sub(add(m3, p3), p1), sub(sub(six(c0), m1), three(add(p2, m2)))),
        '_769': add(sub(add(m3, p3), m1), sub(sub(six(c0), p1), three(add(m2, p2)))),
        '_805': add(sub(sub(six(c0), m1), three(add(p2, m2))), sub(add(m3, p3), p1)),
        'hp7': add(sub(add(p3, m3), p1), sub(sub(six(c0), m1), three(add(p2, m2)))),
        'src': add(sub(sub(sub(add(p3, m3), m1), p1), three(add(p2, m2))), six(c0)),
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

    outdir = os.path.join(D, 'statetrace')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])
    cfa = load(os.path.join(outdir, 'cfa.f32'))
    bh_plane = load(os.path.join(outdir, 'bufferH.f32'))
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)
    print('%s tile (%d,%d) %dx%d' % (name, tv, th, tile_rows, tile_cols))

    # `bufferH[col - 3]` of row `r` is at plane[r * W + (col - 3)]; row 4 is the first written.
    # Most of these trees agree bit for bit on smooth data, so the informative statistic is not
    # which tree is uniquely right but which trees are *excluded* per column class: a tree with
    # any failing lane cannot be that lane's tree.
    fail = defaultdict(Counter)
    lanes = Counter()
    for row in range(4, tile_rows - 4):
        base = row * W
        for col in range(3, tile_cols - 3):
            i = base + col
            taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
            want = bits(bh_plane[base + col - 3])
            cand = {k: mul(v, v) for k, v in trees(*taps).items()}
            off = col - 3
            lanes[off & 3] += 1
            for k, v in cand.items():
                if bits(v) != want:
                    fail[off & 3][k] += 1
    print('  lanes each tree FAILS, by (col-3)&3 (a tree with >0 cannot be that lane\'s):')
    for k in sorted(fail):
        print('    %d of %d:  %s' % (k, lanes[k], '   '.join(
            '%s %d' % (n, c) for n, c in fail[k].most_common() if c)))

    # The same, per column offset, so a run structure becomes visible.
    print('  per column offset (the tree that explains every row of that column):')
    runs = []
    for off in range(0, min(tile_cols - 6, W)):
        bad = Counter()
        n = 0
        for row in range(4, tile_rows - 4):
            base = row * W
            col = off + 3
            if col >= tile_cols - 3:
                break
            i = base + col
            taps = (cfa[i - 3], cfa[i - 2], cfa[i - 1], cfa[i], cfa[i + 1], cfa[i + 2], cfa[i + 3])
            want = bits(bh_plane[base + off])
            cand = {k: mul(v, v) for k, v in trees(*taps).items()}
            n += 1
            for k, v in cand.items():
                if bits(v) != want:
                    bad[k] += 1
        ok = [k for k in trees(0, 0, 0, 0, 0, 0, 0) if bad[k] == 0]
        runs.append((off, ','.join(ok) if ok else 'none'))
    compact = []
    for off, nm in runs:
        if compact and compact[-1][2] == nm:
            compact[-1] = (compact[-1][0], off, nm)
        else:
            compact.append((off, off, nm))
    for c in compact:
        print('    %3d..%-3d  %s' % c)


main()
