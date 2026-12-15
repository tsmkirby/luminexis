"""Remove one `-ffast-math` member at a time from the shipped flag set and score the result.

`cref/subsets.py` shows `-fassociative-math` alone closes 88 % of the port's residual, so
association is the bulk of it. This asks the complementary question: of the bundle the shipped
build actually used, which members are load-bearing? Each is removed from `-ffast-math` in turn,
and the residual against the capture (tile grid at the frame phase) is reported.

    python cref/ablations.py            # against harness_ship.exe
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

ABLATIONS = [
    ('(none)', []),
    ('no-assoc', ['-fno-associative-math']),
    ('no-recip', ['-fno-reciprocal-math']),
    ('no-signed0', ['-fsigned-zeros']),
    ('finite', ['-ffinite-math-only']),
    ('no-complex', ['-fno-cx-limited-range']),
    ('errno', ['-fmath-errno']),
    ('rounding', ['-frounding-math']),
    ('trapping', ['-ftrapping-math']),
    ('contract-off', ['-ffp-contract=off']),
    ('no-slp', ['-fno-tree-slp-vectorize']),
    ('no-vect', ['-fno-tree-vectorize']),
]


def main():
    ref = sys.argv[1] if len(sys.argv) > 1 else 'harness_ship.exe'
    print('%-18s %10s' % ('ablated', 'differ'))
    for name, extra in ABLATIONS:
        exe = os.path.join(D, 'abl_%s.exe' % name.strip('()').replace('-', '_'))
        env = dict(os.environ)
        env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
        cmd = ' '.join([GCC] + SHIP + extra + ['-I' + SRC, 'harness.c', '-o', exe, '-lm'])
        p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
        if p.returncode:
            print('%-18s build failed: %s' % (name, p.stderr.strip().splitlines()[:1]))
            continue
        out = subprocess.run([sys.executable, os.path.join(D, 'twoexe.py'), ref, exe],
                             cwd=CRATE, capture_output=True, text=True)
        total = next((int(l.split()[1]) for l in out.stdout.splitlines() if l.startswith('TOTAL')), None)
        print('%-18s %10s' % (name, total))


main()
