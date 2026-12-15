"""Is the probe's vectorised loop column-shifted, or does it compute different taps?

`cref/probe/hpmap3.py` showed the shipped value at a column differ from *every* regrouping of that
column's seven taps by several percent, which no reassociation can do. The SSA reading says the
loop is software-pipelined: the lane that lands in `bufferH[0]` is computed from the *previous*
iteration's loads, so a standalone build of the loop can end up offset by a lane or two. This
prints, for each column, which column's source expression the shipped value actually equals - a
shift of 0 confirming the probe is sound, a shift of k saying how far off it is.

    python cref/probe/hpmap4.py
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
    rng = random.Random(11)
    plane = [f32(rng.random() * 4.0 - 1.0) for _ in range(W * W)]
    inp = os.path.join(D, 'hpmap_in.f32')
    outp = os.path.join(D, 'hpmap_out.f32')
    with open(inp, 'wb') as f:
        f.write(b''.join(struct.pack('<f', v) for v in plane))

    A, B = f32(3.0), f32(6.0)
    add = lambda a, b: f32(a + b)
    sub = lambda a, b: f32(a - b)
    mul = lambda a, b: f32(a * b)

    def src(row, col):
        i = row * W + col
        m3, m2, m1, c0, p1, p2, p3 = [plane[i + d] for d in (-3, -2, -1, 0, 1, 2, 3)]
        v = add(sub(add(sub(sub(m3, m1), p1), p3), mul(A, add(m2, p2))), mul(B, c0))
        return mul(v, v)

    row = 60
    subprocess.run([exe, inp, str(row), str(W), outp], check=True)
    got = struct.unpack('<%df' % W, open(outp, 'rb').read())

    print('%-5s %-14s %s' % ('off', 'shipped', 'matching shifts (of the source expression)'))
    for off in range(0, 20):
        col = 3 + off
        hits = [k for k in range(-4, 5)
                if 3 <= col + k < W - 3 and bits(src(row, col + k)) == bits(got[off])]
        print('%-5d %-14.9g %s' % (off, got[off], hits if hits else 'none'))


main()
