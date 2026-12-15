"""Is `VH_Dir` self-consistent with its own inputs, in both builds?

`cref/probe/pqself.py` found something that reorders the whole problem: the shipped build's own
`PQ_Dir`, recomputed from the source's expression over the shipped build's own exact
`P_CDiff_Hpf`/`Q_CDiff_Hpf` planes, differs on 2232 of 5408 lanes - while the port's `PQ_Dir`
reproduces itself on every lane. In other words the port *is* the source's expression and the
shipped object is not.

This does the same for step 1.2, whose only input is `cfa` (bit-exact on both sides).

    python cref/probe/vhself.py <fixture> [tile_v] [tile_h]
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
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
SHIP = os.path.join(D, 'trace_ship.exe')
W = 112
W1, W2, W3 = W, 2 * W, 3 * W


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', x)


def add(a, b):
    return f32(a + b)


def sub(a, b):
    return f32(a - b)


def mul(a, b):
    return f32(a * b)


def load(path):
    b = open(path, 'rb').read()
    return list(struct.unpack('<%df' % (len(b) // 4), b))


EPSSQ = f32(1e-10)
A3, A6 = f32(3.0), f32(6.0)


def hp7(m3, m1, p1, p3, m2, p2, c0):
    return add(sub(add(m3, p3), p1), sub(sub(mul(c0, A6), m1), mul(add(m2, p2), A3)))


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
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)

    dirs = [os.path.join(D, 'vhs_ship'), os.path.join(D, 'vhs_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)
    for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed' % os.path.basename(exe))

    # Only `V_Stat` is checkable without the lane map: it depends on `bufferV` alone, whose three
    # rows are three `hp7` evaluations at known offsets.
    for side, d in (('shipped', dirs[0]), ('port', dirs[1])):
        cfa = load(os.path.join(d, 'cfa.f32'))
        vh = load(os.path.join(d, 'vh.f32'))
        differ = lanes = 0
        for row in range(5, min(tile_rows - 4, W - 4)):
            for col in range(4, W - 4):
                i = row * W + col
                vs = []
                for drow in (-2, -1, 0):
                    j = i + drow * W
                    v = hp7(cfa[j - W3], cfa[j - W1], cfa[j + W1], cfa[j + W3],
                            cfa[j - W2], cfa[j + W2], cfa[j])
                    vs.append(mul(v, v))
                v_stat = max(add(vs[0], add(vs[1], vs[2])), EPSSQ)
                lanes += 1
                # `VH_Dir = V_Stat / (V_Stat + H_Stat)`; H_Stat is non-negative, so VH_Dir is a
                # monotone function of V_Stat for a fixed H_Stat. Recovering H_Stat from the
                # stored ratio then re-deriving it tests the numerator alone.
                if not (0.0 < vh[i] < 1.0):
                    continue
                h = f32(v_stat * f32(1.0 / vh[i]) - v_stat)
                if bits(f32(v_stat / add(v_stat, h))) != bits(vh[i]):
                    differ += 1
        print('%s: V_Stat -> ratio round-trip fails on %d of %d lanes' % (side, differ, lanes))


main()
