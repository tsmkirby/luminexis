"""Solve the remaining lane-dependent statements one at a time, on exact upstream planes.

`cref/stages.py` on `synthetic__bayer-phase-ramp_RGGB_c0000` reports the first plane that differs
and how much, against the shipped build's own dumps:

```text
cfa      0 / 12544     step 0 is exact
vh     318 / 10816     step 1.2
lpf    100 /  5832     step 2 - reads only cfa, which is exact
g       34 /  5408     step 3 - reads cfa, lpf, vh, so downstream
pcd      0 /  5618     step 4.0 is exact
qcd      0 /  5618
pq     250 /  5408     step 4.1 - reads only pcd and qcd, which are exact
r0a     37 /  5408     step 4.2 - reads g, pq
r2a     26 /  5408
```

So three statements are wrong, and two of them (`lpf`, `pq`) can be solved in isolation: their
inputs are bit-exact planes the shipped build wrote. This enumerates every association in the
space, keeps the ones that reproduce each lane's shipped value, and reports the map by the lane
index gcc would key on.

    python cref/probe/stagesolve.py <fixture> [tile_v] [tile_h]
"""

import json
import os
import re
import struct
import subprocess
import sys
from collections import Counter, OrderedDict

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


def mul(a, b):
    return f32(a * b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


EPSSQ = f32(1e-10)


def sums3(a, b, c):
    """Every two-way split of a three-term sum, named by the pair added first."""
    return OrderedDict([
        ('ab|c', add(add(a, b), c)),
        ('ac|b', add(add(a, c), b)),
        ('bc|a', add(add(b, c), a)),
        ('a|bc', add(a, add(b, c))),
        ('b|ac', add(b, add(a, c))),
        ('c|ab', add(c, add(a, b))),
    ])


def ring4(p, q, r, s):
    """Every pairing of a four-term ring."""
    return OrderedDict([
        ('(p+q)+(r+s)', add(add(p, q), add(r, s))),
        ('(p+r)+(q+s)', add(add(p, r), add(q, s))),
        ('(p+s)+(q+r)', add(add(p, s), add(q, r))),
        ('((p+q)+r)+s', add(add(add(p, q), r), s)),
        ('(p+(q+r))+s', add(add(p, add(q, r)), s)),
    ])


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

    outdir = os.path.join(D, 'stateship')
    os.makedirs(outdir, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), outdir, str(tv), str(th)], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])

    cfa = load(os.path.join(outdir, 'cfa.f32'))
    lpf = load(os.path.join(outdir, 'lpf.f32'))
    pcd = load(os.path.join(outdir, 'pcd.f32'))
    qcd = load(os.path.join(outdir, 'qcd.f32'))
    pq = load(os.path.join(outdir, 'pq.f32'))
    print('%s tile (%d,%d)' % (name, tv, th))

    # ---- step 2
    half, quarter = f32(0.5), f32(0.25)
    hits = Counter()
    unsolved = 0
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        for col in range(start, W - 2, 2):
            far_taps = (cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1], cfa[indx + W + 1])
            near_taps = (cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1])
            c0 = cfa[indx]
            want = bits(lpf[lp])
            found = []
            for fk, fs in ring4(*far_taps).items():
                far = mul(fs, quarter)
                for nk, ns in ring4(*near_taps).items():
                    near = mul(ns, half)
                    for ok, ov in (('(f+n)+c', add(add(far, near), c0)),
                                   ('(n+f)+c', add(add(near, far), c0)),
                                   ('c+(f+n)', add(c0, add(far, near)))):
                        if bits(ov) == want:
                            found.append('%s %s %s' % (fk, nk, ok))
            if len(found) == 1:
                hits[found[0]] += 1
            elif not found:
                unsolved += 1
            else:
                hits['ambiguous(%d)' % len(found)] += 1
            indx += 2
            lp += 1
    print('  step 2 (lpf): %d unsolved of %d lanes' % (unsolved, sum(hits.values()) + unsolved))
    for k, n in hits.most_common(8):
        print('    %-52s %6d' % (k, n))

    # ---- step 4.1
    hits = Counter()
    percol = {}
    unsolved = 0
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        indx2 = indx // 2
        indx3 = (indx - W - 1) // 2
        indx4 = (indx + W - 1) // 2
        for col in range(start, W - 4, 2):
            want = bits(pq[indx2])
            found = []
            for pk, ps in sums3(pcd[indx3], pcd[indx2], pcd[indx4 + 1]).items():
                pp = max(ps, EPSSQ)
                for qk, qs in sums3(qcd[indx3 + 1], qcd[indx2], qcd[indx4]).items():
                    qq = max(qs, EPSSQ)
                    for dk, d in (('P+Q', add(pp, qq)), ('Q+P', add(qq, pp))):
                        if bits(f32(pp / d)) == want:
                            found.append('%s %s %s' % (pk, qk, dk))
            off = (col - start) & 7
            if len(found) == 1:
                hits[found[0]] += 1
                percol.setdefault(off, Counter())[found[0]] += 1
            elif not found:
                unsolved += 1
                percol.setdefault(off, Counter())['NONE'] += 1
            else:
                hits['ambiguous(%d)' % len(found)] += 1
            indx += 2
            indx2 += 1
            indx3 += 1
            indx4 += 1
    print('  step 4.1 (pq): %d unsolved' % unsolved)
    for k, n in hits.most_common(8):
        print('    %-52s %6d' % (k, n))
    print('    by (col-start)&7:')
    for off in sorted(percol):
        top = percol[off].most_common(2)
        print('      %d  %s' % (off, '   '.join('%s %d' % t for t in top)))


main()
