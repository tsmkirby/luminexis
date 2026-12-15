"""Is the shipped lowering's vectorisation per-pixel (SLP) or position-dependent (loop)?

This decides whether a transcription can be uniform per statement. A statement lowered by SLP
builds a vector out of one pixel's taps, so every pixel goes through the same association and
the port can write one expression. A statement lowered by loop vectorisation splits the column
range into a peeled prologue, a packed body and a scalar tail, each with a *different*
association, so the port would have to reproduce the split.

`cref/ablations.py` shows association alone closes 88 % of the residual, so the flag set is the
same; this separates the two vectorisers, which `-O3` enables together.

    python cref/vectype.py
"""

import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
SHIP = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
        '-fexpensive-optimizations', '-std=c99']

VARIANTS = [
    ('ship', []),
    ('slp-only', ['-fno-tree-loop-vectorize']),
    ('loop-only', ['-fno-tree-slp-vectorize']),
    ('no-vector', ['-fno-tree-vectorize']),
    ('slp-only+generic', ['-fno-tree-loop-vectorize', '-mtune=generic']),
]


def main():
    ref = sys.argv[1] if len(sys.argv) > 1 else 'harness_ship.exe'
    print('%-22s %10s %10s' % ('vectorisers', 'differ', 'rcd'))
    for name, extra in VARIANTS:
        exe = os.path.join(D, 'vt_%s.exe' % name.replace('+', '_'))
        env = dict(os.environ)
        env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
        cmd = ' '.join([GCC] + SHIP + extra + ['-I' + SRC, 'harness.c', '-o', exe, '-lm'])
        p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
        if p.returncode:
            print('%-22s build failed' % name)
            continue
        out = subprocess.run([sys.executable, os.path.join(D, 'twoexe.py'), ref, exe],
                             cwd=CRATE, capture_output=True, text=True)
        row = next((l.split() for l in out.stdout.splitlines() if l.startswith('TOTAL')), None)
        print('%-22s %10s %10s' % (name, row[1] if row else '?', row[3] if row else '?'))


main()
