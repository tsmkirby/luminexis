"""Debug: what does the shipped build compute at one column of `rcd.c:205`, and why does no
candidate tree match it?

`cref/probe/hpmap.py` prints `NONE` for most columns, which means the value the compiled loop
produces is not any regrouping of the seven taps under strict float32 evaluation. That can only
be one of: FMA contraction (the source's `#pragma GCC optimize ("fp-contract=fast")`), a different
load set than the source's own window, or a bug in this probe. This prints the numbers for one
column so the cause is visible rather than guessed.

    python cref/probe/hpmap3.py
"""

import os
import random
import struct
import subprocess

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref', 'probe')
W = 112


def f32(x):
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def main():
    exe = os.path.join(D, 'hpmap.exe')
    rng = random.Random(7)
    plane = [f32(rng.random() * 4.0 - 1.0) for _ in range(W * W)]
    inp = os.path.join(D, 'hpmap_in.f32')
    outp = os.path.join(D, 'hpmap_out.f32')
    with open(inp, 'wb') as f:
        f.write(b''.join(struct.pack('<f', v) for v in plane))

    row = 60
    subprocess.run([exe, inp, str(row), str(W), outp], check=True)
    got = struct.unpack('<%df' % W, open(outp, 'rb').read())

    A, B = f32(3.0), f32(6.0)
    add = lambda a, b: f32(f32(a) + f32(b))
    sub = lambda a, b: f32(f32(a) - f32(b))
    mul = lambda a, b: f32(f32(a) * f32(b))

    for col in (10, 40, 70):
        idx = row * W + col
        m3, m2, m1, c0, p1, p2, p3 = [plane[idx + d] for d in (-3, -2, -1, 0, 1, 2, 3)]
        # the source's expression, evaluated strictly left to right in float32
        src = add(sub(sub(sub(m3, m1), p1), mul(A, add(m2, p2))), mul(B, c0))
        # the same with the multiply distributed over the addition (exact only if no rounding)
        dist = add(sub(sub(m3, m1), p1), sub(mul(A, m2), mul(-A, p2)))
        print('col %d  shipped %.9g   src %.9g   %s' % (
            col, got[col - 3], mul(src, src),
            'MATCH' if bits(mul(src, src)) == bits(got[col - 3]) else 'differ'))
        # how many ULP apart, in the unsquared value's own scale
        print('        taps %.6g %.6g %.6g %.6g %.6g %.6g %.6g' % (m3, m2, m1, c0, p1, p2, p3))
        print('        sqrt(shipped) %.9g   sqrt(src) %.9g' % (
            abs(got[col - 3]) ** 0.5, abs(mul(src, src)) ** 0.5))


main()
