"""Stack the candidate lowerings and measure the residual after each.

The measurement this settles: with the tile grid anchored at the *frame* origin
(`cref/phaseshift_all.py`), the unmodified sources built with `build.ninja`'s flags reproduce
every lane of every windowed capture - `harness_ship.exe` scores 0 of 11,059,200. So the
capture residual is not a lowering difference at all; it is the grid's phase.

What remains is the gap between the port and that shipped build, and that gap *is* lowering:
`harness_ieee.exe` (the port's arithmetic) is 2,259,724 lanes away. This script stacks the
transcribed lowerings on top of the IEEE build - with the phase corrected, so the two effects
are not confounded - and reports what each one closes.

    python cref/stack.py
"""

import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
SHIP = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only', '-fexpensive-optimizations', '-std=c99']
IEEE = ['-O3', '-DNDEBUG', '-fno-fast-math', '-std=c99']

# (label, patcher, patcher args) applied to a copy of rcd.c; None means unmodified.
LAYERS = [
    ('none', None, []),
    ('hp-tree', 'probe/tree2.py', []),
    ('pq-body', 'probe/patch2.py', ['pq', 'body']),
    ('vh-body', 'probe/patch2.py', ['vh', 'body']),
    ('pq+vh', 'probe/patch2.py', ['both', 'body']),
    ('recip-both', 'probe/patch.py', ['both']),
]


def build(label, patcher, pargs, flags, tag):
    rcd = src_rcd(label, patcher, pargs)
    body = ('#define RCD_FILE "%s"\n#define PPG_FILE "%s"\n#define BASICS_FILE "%s"\n'
            '#define PASSTHROUGH_FILE "%s"\n#include "harness_probe.c"\n'
            % (rcd, SRC + '/ppg.c', SRC + '/basics.c', SRC + '/passthrough.c'))
    drv = os.path.join(D, 'probe', 'st_%s_%s.c' % (label.replace('+', '_'), tag))
    open(drv, 'w').write(body)
    exe = os.path.join(D, 'st_%s_%s.exe' % (label.replace('+', '_'), tag))
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    cmd = ' '.join([GCC] + flags + ['-I' + SRC, '-I' + D, '-I' + os.path.join(D, 'probe'), drv, '-o', exe, '-lm'])
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode != 0:
        print('  BUILD FAILED', label, tag, p.stderr.strip().splitlines()[:2])
        return None
    return exe


def src_rcd(label, patcher, pargs):
    if patcher is None:
        return SRC + '/rcd.c'
    out = os.path.join(D, 'probe', 'st_%s.c' % label.replace('+', '_'))
    subprocess.run([sys.executable, os.path.join(D, patcher), SRC + '/rcd.c', out] + pargs,
                   check=True, capture_output=True)
    return out


def score(exe):
    out = subprocess.run([sys.executable, os.path.join(D, 'phaseshift_all.py'), exe],
                         cwd=CRATE, capture_output=True, text=True)
    for l in out.stdout.splitlines():
        if l.startswith('TOTAL'):
            return int(l.split()[1])
    return None


def main():
    print('%-12s %8s %10s' % ('build', 'flags', 'differ'))
    for label, patcher, pargs in LAYERS:
        for tag, flags in (('ship', SHIP), ('ieee', IEEE)):
            exe = build(label, patcher, pargs, flags, tag)
            if exe is None:
                continue
            print('%-12s %8s %10d' % (label, tag, score(exe)))


main()
