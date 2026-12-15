"""Which pairing does the shipped build use for step 2's low pass, per column?

Step 2 (`rcd.c:221-231`) reads only `cfa` and writes only `lpf`, so the shipped `cfa` and `lpf`
planes from `cref/trace_ship.exe` decide it directly - no dependency on any other step, and no
end-to-end scoring noise. `cref/probe/forest.py --raw --bb 112` is the SLP body and `--bb 119` the
scalar tail, and they pair the eight taps differently:

```text
tail  near = ((p[+w1] + p[-w1]) + (p[+1] + p[-1])) * 0.5
      far  = ((p[-w1+1] + p[-w1-1]) + (p[+w1+1] + p[+w1-1])) * 0.25
      lpf  = (far + near) + c0

body  the same three sums with the lanes permuted by the SLP load pattern
```

This solves each column for the pairing that reproduces the shipped `lpf` bit for bit.

    python cref/probe/lpftrace.py <fixture> [tile_v] [tile_h]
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
W = 112
W1 = W


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def add(a, b):
    return f32(a + b)


def mul(a, b):
    return f32(a * b)


def load(path, n):
    b = open(path, 'rb').read()
    v = struct.unpack('<%df' % (len(b) // 4), b)
    return list(v[:n])


def pairings(taps):
    """Every association of the near ring, the far ring and the final sum, named."""
    f0, f1, f2, f3, n0, n1, n2, n3, c0 = taps
    half, quarter = f32(0.5), f32(0.25)
    out = {}
    # the tail's: far = (f0+f1)+(f2+f3), near = (n0+n1)+(n2+n3)
    far_a = mul(add(add(f0, f1), add(f2, f3)), quarter)
    near_a = mul(add(add(n0, n1), add(n2, n3)), half)
    out['tail'] = add(add(far_a, near_a), c0)
    # far = (f0+f2)+(f1+f3), near = (n0+n2)+(n1+n3): the SLP body's lane grouping
    far_b = mul(add(add(f0, f2), add(f1, f3)), quarter)
    near_b = mul(add(add(n0, n2), add(n1, n3)), half)
    out['body'] = add(add(far_b, near_b), c0)
    # (near + far) + c0
    out['tail-nf'] = add(add(near_a, far_a), c0)
    # c0 + (near + far)
    out['src'] = add(c0, add(near_a, far_a))
    # far and near added first, then scaled
    out['scale-last'] = add(mul(add(add(add(f0, f1), add(f2, f3)),
                                  mul(add(add(n0, n1), add(n2, n3)), f32(2.0))), quarter), c0)
    return out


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

    cfa = load(os.path.join(outdir, 'cfa.f32'), W * W)
    lpf = load(os.path.join(outdir, 'lpf.f32'), W * W // 2)

    rowStart, colStart = tv * 92, th * 92
    tile_rows = min(min(rowStart + W, bh) - rowStart, W)
    tile_cols = min(min(colStart + W, bw) - colStart, W)
    print('%s tile (%d,%d) %dx%d' % (name, tv, th, tile_rows, tile_cols))

    fc = None
    # FC(row, col, filters)
    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    solved = []
    for row in range(2, max(tile_rows - 2, 0)):
        start = 2 + (FC(row, 0) & 1)
        for col in range(start, max(tile_cols - 2, 0), 2):
            i = row * W + col
            lp = i // 2
            taps = (cfa[i - W1 + 1], cfa[i - W1 - 1], cfa[i + W1 + 1], cfa[i + W1 - 1],
                    cfa[i + W1], cfa[i - W1], cfa[i + 1], cfa[i - 1], cfa[i])
            cand = pairings(taps)
            hit = [k for k, v in cand.items() if bits(v) == bits(lpf[lp])]
            solved.append((row, col, hit[0] if len(hit) == 1 else '|'.join(hit) or 'NONE'))

    # Report the map per (col - start) & 7 and per col & 3, over all rows, so the pattern shows.
    from collections import Counter
    for key_name, key in [('(col-start)&7', lambda r, c: (c - (2 + (FC(r, 0) & 1))) & 7),
                          ('col&3', lambda r, c: c & 3),
                          ('col&7', lambda r, c: c & 7)]:
        tally = {}
        for row, col, name_ in solved:
            tally.setdefault(key(row, col), Counter())[name_] += 1
        print('  by %s:' % key_name)
        for k in sorted(tally):
            top = tally[k].most_common(2)
            print('    %-2d %s' % (k, '  '.join('%s:%d' % t for t in top)))


main()
