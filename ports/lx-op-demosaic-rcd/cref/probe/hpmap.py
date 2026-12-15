"""Which tree does the shipped build give each column of `rcd.c:205`?

`cref/probe/tu.optimized` prints four body trees and four peeled ones, but reading *which column
gets which* off the SSA is easy to get wrong: the SLP lanes share loads across columns, so a lane's
operands are not its own window written in the same order. This measures it instead.

`cref/probe/hpmap.c` is `rcd.c:205`'s loop verbatim, compiled with `build.ninja`'s flags, and it
writes `bufferH` for one row. This script evaluates every candidate association at every column in
float32 and prints the one the shipped build actually used, as a run-length encoded map.

    python cref/probe/hpmap.py           # tileCols 112, several rows
    python cref/probe/hpmap.py 47        # a partial tile

The candidates are named by the SSA name the dump gives them (`_949` ... `_805`), plus `hp7` for
the tree the vertical sites use and `src` for the source's own left-associative expression.
"""

import os
import random
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref', 'probe')
GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
FLAGS = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
         '-fexpensive-optimizations', '-std=c99']
W = 112


def f32(x):
    """Round a Python double to float32, which is what the hardware stores."""
    return struct.unpack('<f', struct.pack('<f', x))[0]


def bits(x):
    return struct.pack('<f', f32(x))


def build():
    exe = os.path.join(D, 'hpmap.exe')
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    p = subprocess.run([GCC] + FLAGS + ['-o', exe, os.path.join(D, 'hpmap.c'), '-lm'],
                       cwd=D, env=env, capture_output=True, text=True)
    if p.returncode:
        print(p.stdout[-3000:], p.stderr[-3000:])
        raise SystemExit('build failed')
    return exe


def add(a, b):
    return f32(f32(a) + f32(b))


def sub(a, b):
    return f32(f32(a) - f32(b))


def mul(a, b):
    return f32(f32(a) * f32(b))


def trees(m3, m2, m1, c0, p1, p2, p3):
    """Every candidate association of the seven taps, each with float32 rounding per operation."""
    A, B = f32(3.0), f32(6.0)
    six = lambda x: mul(x, B)
    three = lambda x: mul(x, A)
    out = {}

    # _949  ((p3 - p1) - (m1 + 3*(p2 + m2))) + (m3 + 6*c0)
    out['_949'] = add(sub(sub(p3, p1), add(m1, three(add(p2, m2)))), add(m3, six(c0)))
    # _2411 ((6*c0 - p1) - m1) + ((m3 + p3) - 3*(m2 + p2))
    out['_2411'] = add(sub(sub(six(c0), p1), m1), sub(add(m3, p3), three(add(m2, p2))))
    # _2359/(tail _724) (6*c0 + (m3 + p3)) - (3*(m2 + p2) + (p1 + m1))
    out['_2359'] = sub(add(six(c0), add(m3, p3)), add(three(add(m2, p2)), add(p1, m1)))
    # _1933 ((m3 + p3) - p1) + ((6*c0 - m1) - 3*(p2 + m2))
    out['_1933'] = add(sub(add(m3, p3), p1), sub(sub(six(c0), m1), three(add(p2, m2))))
    # _769  ((m3 + p3) - m1) + ((6*c0 - p1) - 3*(m2 + p2))
    out['_769'] = add(sub(add(m3, p3), m1), sub(sub(six(c0), p1), three(add(m2, p2))))
    # _805  ((6*c0 - m1) - 3*(p2 + m2)) + ((m3 + p3) - p1)
    out['_805'] = add(sub(sub(six(c0), m1), three(add(p2, m2))), sub(add(m3, p3), p1))
    # hp7  ((p3 + m3) - p1) + ((6*c0 - m1) - 3*(p2 + m2))
    out['hp7'] = add(sub(add(p3, m3), p1), sub(sub(six(c0), m1), three(add(p2, m2))))
    # src  the source's own left-associative expression
    out['src'] = add(sub(sub(sub(m3, m1), p1), three(add(m2, p2))), six(c0))
    return {k: mul(v, v) for k, v in out.items()}


def main():
    tile_cols = int(sys.argv[1]) if len(sys.argv) > 1 else W
    exe = build()
    rng = random.Random(20261215)
    plane = [f32(rng.random() * 4.0 - 1.0) for _ in range(W * W)]
    inp = os.path.join(D, 'hpmap_in.f32')
    outp = os.path.join(D, 'hpmap_out.f32')
    with open(inp, 'wb') as f:
        f.write(b''.join(struct.pack('<f', v) for v in plane))

    for row in (4, 5, 60, 100):
        subprocess.run([exe, inp, str(row), str(tile_cols), outp], check=True)
        got = struct.unpack('<%df' % W, open(outp, 'rb').read())
        names = []
        for col in range(3, tile_cols - 3):
            idx = row * W + col
            taps = [plane[idx + d] for d in (-3, -2, -1, 0, 1, 2, 3)]
            cand = trees(*taps)
            hit = [k for k, v in cand.items() if bits(v) == bits(got[col - 3])]
            names.append(hit[0] if len(hit) == 1 else ('|'.join(hit) if hit else 'NONE'))
        runs = []
        for k, name in enumerate(names):
            if runs and runs[-1][2] == name:
                runs[-1] = (runs[-1][0], k, name)
            else:
                runs.append((k, k, name))
        print('tileCols=%d row=%d' % (tile_cols, row))
        print('  ' + ' '.join('%d..%d:%s' % r for r in runs))
        print()


main()
