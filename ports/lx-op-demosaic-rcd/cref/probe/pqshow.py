"""Print the step-4.1 lanes that no association explains, with their actual numbers.

`cref/probe/pqsolve2.py` reports ~4 % of step 4.1's lanes unexplained by any grouping of the
three-term sums, any denominator order and any division form. That is a lot, and it points at
something other than a regrouping, so this prints the arithmetic instead of a count.

    python cref/probe/pqshow.py <fixture> [tile_v] [tile_h] [how many]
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


def main():
    name = sys.argv[1]
    tv = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    th = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    want_n = int(sys.argv[4]) if len(sys.argv) > 4 else 10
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

    def ulp(a, b):
        return abs(struct.unpack('<i', bits(a))[0] - struct.unpack('<i', bits(b))[0])

    shown = 0
    bad = 0
    total = 0
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        indx2 = indx // 2
        indx3 = (indx - W - 1) // 2
        indx4 = (indx + W - 1) // 2
        for col in range(start, max(tile_cols - 4, 0), 2):
            total += 1
            p3, p2, p4 = pcd[indx3], pcd[indx2], pcd[indx4 + 1]
            q3, q2, q4 = qcd[indx3 + 1], qcd[indx2], qcd[indx4]
            pst = max(add(add(p3, p2), p4), EPS)
            qst = max(add(add(q3, q2), q4), EPS)
            got = f32(pst / add(pst, qst))
            want = shipped[indx2]
            if bits(got) != bits(want):
                bad += 1
                if shown < want_n:
                    shown += 1
                    print('row %3d col %3d indx2 %5d' % (row, col, indx2))
                    print('   P: %r %r %r -> %r' % (p3, p2, p4, pst))
                    print('   Q: %r %r %r -> %r' % (q3, q2, q4, qst))
                    print('   got  %r  want %r   %d ulp' % (got, want, ulp(got, want)))
            indx += 2
            indx2 += 1
            indx3 += 1
            indx4 += 1
    print('left-associative source order differs on %d of %d lanes' % (bad, total))


main()
