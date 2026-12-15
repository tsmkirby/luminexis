"""Score an edit by the *digest* gate's residual, since that is the gate that still fails.

`cref/ab1.py` scores by `reconstructed_lanes_match_the_capture`, which P4-43 has now driven to 0 -
so it can no longer tell a better edit from a worse one. The assertion that still fails is
`every_served_fixture_matches_the_reference_source`, whose residual `cref/parity.py` reports lane by
lane against `cref/shipped.exe`. This does the same, sums it, and A/Bs one edit at a time the way
`ab1.py` does: write, build, score, restore.

    python cref/abdigest.py <old> <new>            # one edit, as literal text
    python cref/abdigest.py --file edits.py        # a file defining CANDIDATES = [(label, old, new)]

The number printed is the total differing lanes over the 33 fixtures the digest covers, and the
`bit identical` count, so both directions of progress are visible.
"""

import os
import re
import shutil
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')
PARITY = os.path.join(CRATE, 'cref', 'parity.py')


def score():
    p = subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                       cwd=CRATE, capture_output=True, text=True)
    if p.returncode:
        return None
    q = subprocess.run([sys.executable, PARITY], cwd=CRATE, capture_output=True, text=True)
    m = None
    for line in q.stdout.splitlines():
        g = re.search(r'bit identical: (\d+) of (\d+).*lanes off overall: (\d+)', line)
        if g:
            m = (int(g.group(3)), int(g.group(1)))
    return m


def run(label, old, new, original, base):
    if old not in original:
        print('%-58s PATTERN ABSENT' % label, flush=True)
        return
    open(SRC, 'w', encoding='utf-8').write(original.replace(old, new, 1))
    got = score()
    open(SRC, 'w', encoding='utf-8').write(original)
    if got is None:
        print('%-58s build failed' % label, flush=True)
        return
    lanes, exact = got
    print('%-58s %8d lanes  %2d exact  (%+d lanes, %+d exact)'
          % (label, lanes, exact, lanes - base[0], exact - base[1]), flush=True)


def main():
    original = open(SRC, encoding='utf-8').read()
    backup = SRC + '.abdigest'
    shutil.copyfile(SRC, backup)
    try:
        base = score()
        if base is None:
            raise SystemExit('baseline build failed')
        print('baseline %d lanes, %d fixtures bit identical' % base, flush=True)
        if sys.argv[1] == '--file':
            ns = {}
            exec(open(sys.argv[2], encoding='utf-8').read(), ns)
            for label, old, new in ns['CANDIDATES']:
                run(label, old, new, original, base)
        else:
            run('candidate', sys.argv[1], sys.argv[2], original, base)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                       cwd=CRATE, capture_output=True)


main()
