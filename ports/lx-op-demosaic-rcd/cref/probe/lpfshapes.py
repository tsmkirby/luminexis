"""Step 2's three code shapes, transcribed from the dump, tested bit-for-bit.

`cref/probe/forest.py --raw --bb 111/112/115/116/119/121` shows gcc emitting step 2 in three shapes.
Resolving the hoisted cursor arithmetic in bb 115 and bb 116 to float indices gives:

```text
bb 112  the 4-lane SLP body, and bb 121 the scalar tail it falls back to:
        far  = (c[-w1+1] + c[-w1-1]) + (c[+w1+1] + c[+w1-1])        <- by row
        near = (c[+w1]   + c[-w1]  ) + (c[+1]    + c[-1]  )
        lpf  = ((far * 0.25) + (near * 0.5)) + c[0]

bb 116  the epilogue's second pair, which is the body's:
        far  = (c[-w1-1] + c[-w1+1]) + (c[+w1+1] + c[+w1-1])        <- by row, halves exchanged
        lpf  = ((far * 0.25) + (near * 0.5)) + c[0]

bb 115  the epilogue's first pair, which is not:
        far  = (c[-w1-1] + c[+w1-1]) + (c[+w1+1] + c[-w1+1])        <- by column
        lpf  = ((near * 0.5) + c[0]) + (far * 0.25)                  <- centre inside
```

This evaluates all three over the shipped `cfa` and prints, per loop iteration, which of them
reproduces the shipped `lpf` cell on every row - so the shape boundaries and the tile-height
independence are both measured, not assumed.

    python cref/probe/lpfshapes.py <fixture> [tile_v] [tile_h]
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
OUT = os.path.join(D, 'lpfshapes')
W = 112
W1 = 112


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


def body(c, i):
    far = add(add(c[i - W1 + 1], c[i - W1 - 1]), add(c[i + W1 + 1], c[i + W1 - 1]))
    near = add(add(c[i + W1], c[i - W1]), add(c[i + 1], c[i - 1]))
    return add(add(mul(far, f32(0.25)), mul(near, f32(0.5))), c[i])


def epi_lo(c, i):
    near = add(add(c[i + W1], c[i - W1]), add(c[i + 1], c[i - 1]))
    far = add(add(c[i - W1 - 1], c[i + W1 - 1]), add(c[i + W1 + 1], c[i - W1 + 1]))
    return add(add(mul(near, f32(0.5)), c[i]), mul(far, f32(0.25)))


def epi_hi(c, i):
    far = add(add(c[i - W1 - 1], c[i - W1 + 1]), add(c[i + W1 + 1], c[i + W1 - 1]))
    near = add(add(c[i + W1], c[i - W1]), add(c[i + 1], c[i - 1]))
    return add(add(mul(far, f32(0.25)), mul(near, f32(0.5))), c[i])


SHAPES = {'body': body, 'epi_lo': epi_lo, 'epi_hi': epi_hi}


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

    ok_of = {}
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        lp = indx // 2
        k = 0
        for col in range(start, W - 2, 2):
            want = bits(lpf[lp])
            hits = frozenset(n for n, fn in SHAPES.items() if bits(fn(cfa, indx)) == want)
            ok_of.setdefault(k, []).append(hits)
            indx += 2
            lp += 1
            k += 1

    print('%s tv %d th %d: step 2 by loop iteration, per shape' % (name, tv, th))
    runs = []
    for k in sorted(ok_of):
        common = frozenset.intersection(*ok_of[k]) if ok_of[k] else frozenset()
        label = '+'.join(sorted(common)) if common else 'NONE'
        if runs and runs[-1][2] == label:
            runs[-1] = (runs[-1][0], k, label)
        else:
            runs.append((k, k, label))
    for a, b, label in runs:
        print('  k %3d..%-3d  %s' % (a, b, label))


main()
