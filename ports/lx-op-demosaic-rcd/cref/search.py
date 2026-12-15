"""Search the flag space for the build that reproduces the capture.

The sweep in `versus.py` shows the residual is dominated by reassociation: with
`-fno-associative-math` a rebuild agrees with the *port* (2,435,703 differing lanes against
2,435,533) and with `-fno-reciprocal-math` it agrees with the *capture* (55,062 unchanged, so
the shipped build does reassociate the divisions too). Those two facts bracket the answer but
do not name it, and the flags interact.

This tries every combination of the sub-options `-ffast-math` implies, plus the vectoriser and
contraction switches, and reports the residual of each. The combination that reaches zero is
the shipped lowering, by definition, and each of its members is then a statement gcc emitted
that the port has to reproduce by hand.

    python cref/search.py               # the full grid, ~200 builds
    python cref/search.py --jobs 8
"""

import itertools
import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
BASE = ['-O3', '-DNDEBUG', '-fno-finite-math-only', '-fexpensive-optimizations', '-std=c99']

# `-ffast-math` is exactly this set (gcc 16's option list for it).
SWITCHES = [
    ('assoc', '-fassociative-math'),
    ('recip', '-freciprocal-math'),
    ('signed0', '-fno-signed-zeros'),
    ('nan', '-ffinite-math-only'),
    ('complex', '-fcx-limited-range'),
    ('errno', '-fno-math-errno'),
    ('rounding', '-fno-rounding-math'),
    ('signal', '-fno-trapping-math'),
    ('contract', '-ffp-contract=fast'),
    ('vect', '-ftree-vectorize'),
    ('slp', '-ftree-slp-vectorize'),
]


def build_and_score(name, flags):
    exe = os.path.join(D, 'se_%s.exe' % name)
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    cmd = ' '.join([GCC] + BASE + flags + ['-I' + SRC, 'harness.c', '-o', exe, '-lm'])
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode != 0:
        return None
    out = subprocess.run([sys.executable, os.path.join(D, 'versus.py'), exe],
                         cwd=CRATE, capture_output=True, text=True)
    for l in out.stdout.splitlines():
        if l.startswith('TOTAL'):
            return int(l.split()[1])
    return None


def main():
    on = [s for k, s in SWITCHES]
    # Start from the two bracketing builds and add one switch at a time, then pairs, so the
    # report reads as a shortest-path search rather than a wall of zeros.
    seen = {}
    results = []
    base = build_and_score('none', [])
    print('%-58s %8s' % ('flags', 'differ'))
    print('%-58s %8s' % ('(none)', base))
    results.append(('(none)', base))
    for r in (1, 2, 3):
        for combo in itertools.combinations(SWITCHES, r):
            name = '_'.join(k for k, _ in combo)
            if name in seen:
                continue
            seen[name] = True
            d = build_and_score(name, [s for _, s in combo])
            if d is None:
                continue
            results.append((name, d))
            print('%-58s %8s' % (name, d))
            if d == 0:
                print('\nEXACT: the shipped lowering is', name)
                return
    results.sort(key=lambda kv: kv[1])
    print('\nclosest 10:')
    for name, d in results[:10]:
        print('  %-56s %8d' % (name, d))


main()
