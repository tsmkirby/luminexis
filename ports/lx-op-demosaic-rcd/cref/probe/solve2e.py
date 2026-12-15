"""Step 2's unexplained lanes: maybe the two scales are factored, not applied separately.

`cref/probe/solve2c.c` enumerates the ring pairings, the outer grouping and both scale orders, and 88
of 5,832 lanes on `canon_r6` resist all of them. Every form it tries applies `0.5` and `0.25`
separately. `-ffast-math` also allows *distribution*, so gcc may compute the same statement as

    0.5*near + 0.25*far  ==  0.5*(near + 0.5*far)  ==  (near + 0.5*far) * 0.5

which rounds differently. This adds the factored shapes to the search.

    python cref/probe/solve2e.py <fixture> [tile_v] [tile_h]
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
OUT = os.path.join(D, 'solve2e')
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
Q = f32(0.25)
H = f32(0.5)


def outer_forms(fs, ns, c0):
    """Every way to combine the two ring sums and the centre, applying the scales separately."""
    fv, nv = mul(fs, Q), mul(ns, H)
    return {
        '(f+n)+c': add(add(fv, nv), c0),
        'c+(f+n)': add(c0, add(fv, nv)),
        'f+(n+c)': add(fv, add(nv, c0)),
        'n+(f+c)': add(nv, add(fv, c0)),
    }


def factored_forms(fs, ns, c0):
    """The same statement with 0.5 factored out, in each order."""
    # near + 0.5*far, then * 0.5
    inner_a = add(ns, mul(fs, H))
    a = mul(inner_a, H)
    # 0.5*(near + 0.5*far)
    b = mul(H, inner_a)
    # (0.5*near + 0.25*far) written as 0.5*(near + 0.5*far) but with the far scale first
    inner_c = add(mul(fs, Q), ns)
    c = mul(inner_c, H)
    return {
        'factored [(n+0.5f)*0.5]+c': add(a, c0),
        'factored [0.5*(n+0.5f)]+c': add(b, c0),
        'factored [(0.25f+n)*0.5]+c': add(c, c0),
        'factored c+[(n+0.5f)*0.5]': add(c0, a),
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

    from collections import Counter
    bad = Counter()
    lanes = 0
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        for col in range(start, W - 2, 2):
            lanes += 1
            far = [cfa[indx - W - 1], cfa[indx - W + 1], cfa[indx + W - 1], cfa[indx + W + 1]]
            near = [cfa[indx - W], cfa[indx + W], cfa[indx - 1], cfa[indx + 1]]
            c0 = cfa[indx]
            want = bits(lpf[lp])
            for pf in range(3):
                fs = add(add(far[PAIR[pf][0][0]], far[PAIR[pf][0][1]]),
                         add(far[PAIR[pf][1][0]], far[PAIR[pf][1][1]]))
                for pn in range(3):
                    ns = add(add(near[PAIR[pn][0][0]], near[PAIR[pn][0][1]]),
                             add(near[PAIR[pn][1][0]], near[PAIR[pn][1][1]]))
                    for label, v in list(outer_forms(fs, ns, c0).items()) + \
                            list(factored_forms(fs, ns, c0).items()):
                        key = '%d %d %s' % (pf, pn, label)
                        if bits(v) != want:
                            bad[key] += 1
            indx += 2
            lp += 1

    print('%s: step 2, %d lanes' % (name[:40], lanes))
    allkeys = ['%d %d %s' % (pf, pn, lab)
               for pf in range(3) for pn in range(3)
               for lab in list(outer_forms(1.0, 1.0, 1.0).keys())
               + list(factored_forms(1.0, 1.0, 1.0).keys())]
    full = [k for k in allkeys if bad[k] == 0]
    best = min((bad[k], k) for k in allkeys)
    print('  %d of %d forms explain every lane' % (len(full), len(allkeys)))
    for k in full:
        print('    %s' % k)
    print('  best: %d differ -- %s' % best)


main()
