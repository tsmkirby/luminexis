"""Build a family of reference variants and score each against the capture.

Every variant is the same unmodified darktable source (`cref/harness.c`) with one flag
changed, so the table isolates the lowering choices that move the residual. Run from
`cref/`:

    python cref/sweep.py
"""

import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
BASE = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only', '-fexpensive-optimizations', '-std=c99']

VARIANTS = [
    ('ship', []),
    ('noipa', ['-fno-ipa-cp', '-fno-ipa-cp-clone', '-fno-ipa-sra']),
    ('noinline', ['-fno-inline-functions', '-fno-inline-small-functions']),
    ('nosched', ['-fno-schedule-insns', '-fno-schedule-insns2']),
    ('novec_loop', ['-fno-tree-loop-vectorize']),
    ('novec_slp', ['-fno-tree-slp-vectorize']),
    ('norecip', ['-fno-reciprocal-math']),
    ('noassoc', ['-fno-associative-math']),
    ('tune_generic', ['-mtune=generic']),
    ('no_tracer', ['-fno-tree-ter']),
    ('no_dce', ['-fno-dce', '-fno-tree-dce']),
    ('no_unroll', ['-fno-unroll-loops', '-fno-peel-loops']),
]


def main():
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    inc = '-I' + SRC
    results = []
    for name, extra in VARIANTS:
        exe = os.path.join(D, 'sw_%s.exe' % name)
        cmd = ' '.join([GCC] + BASE + extra + [inc, 'harness.c', '-o', exe, '-lm'])
        p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True, shell=False)
        if p.returncode != 0:
            print('%-12s BUILD FAILED %s' % (name, p.stderr.strip().splitlines()[:2]))
            continue
        out = subprocess.run([sys.executable, os.path.join(D, 'versus.py'), exe],
                             cwd=CRATE, capture_output=True, text=True)
        line = [l for l in out.stdout.splitlines() if l.startswith('TOTAL')]
        print('%-12s %s' % (name, line[0] if line else out.stderr.strip()[-200:]))
        results.append((name, line[0] if line else ''))
    print()
    for name, line in results:
        print('%-12s %s' % (name, line))


main()
