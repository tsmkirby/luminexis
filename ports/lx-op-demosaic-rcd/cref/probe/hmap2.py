"""Does `rcd.c:205` really get a different tree per lane? Score against the shipped oracle.

P4-42 concluded from the GIMPLE that the SLP body's four lanes carry four different trees
(`_949`, `_2411`, `_2359`, `_1933`) and transcribed it that way, which took the gate from 344,666
to 97,616. That is a real improvement, so the lane-keyed scheme is closer than one tree - but the
remaining 97,616 lanes have to be explained, and the shipped build's own `bufferH` is the plane
that decides it.

Dumping `bufferH` from an instrumented build is not possible: inserting a call into the loop body
removes exactly the SLP vectorisation the map is a property of (`bufferH` then comes out uniformly
`hp7`, which is what `cref/probe/hsolve.py` printed - a measurement of the instrumented build, not
of the shipped one). So the map is decided the way P4-43's own rules say: by score.

This tries the arrangements that the GIMPLE leaves open, one at a time, and prints each delta.

    python cref/probe/hmap2.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

LANE_CALL = '        hp7_h_lane(off & 3, m3, m2, m1, c0, p1, p2, p3)'
UNIFORM = '        hp7(m3, m1, p1, p3, m2, p2, c0)'

CANDIDATES = [
    # 1. one tree for the whole statement: the vertical sites' `hp7`.
    ('uniform hp7', LANE_CALL, UNIFORM),
    # 2. the lanes in the dump's own order, which is what the port writes today (control).
    ('lane-keyed (as shipped in P4-43)', LANE_CALL, LANE_CALL),
    # 3. `_1933` for every lane - the tree `hp7` already is.
    ('uniform _1933', LANE_CALL, '        hp7_h_lane(3,' + LANE_CALL.split(',', 1)[1]),
    # 4. the body's four trees with the tail falling back on the body's first lane.
    ('tail = body lane 0', 'hp7_h_tail(off - body_cols, m3, m2, m1, c0, p1, p2, p3)',
     'hp7_h_lane(0, m3, m2, m1, c0, p1, p2, p3)'),
]


def gate():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def main():
    original = open(SRC, encoding='utf-8').read()
    backup = SRC + '.hmap2'
    shutil.copyfile(SRC, backup)
    try:
        base = gate()
        print('baseline %d' % base, flush=True)
        for label, old, new in CANDIDATES:
            if old == new:
                print('%-40s (control) %8d' % (label, base))
                continue
            if old not in original:
                print('%-40s PATTERN ABSENT' % label)
                continue
            open(SRC, 'w', encoding='utf-8').write(original.replace(old, new, 1))
            got = gate()
            open(SRC, 'w', encoding='utf-8').write(original)
            print('%-40s %8s' % (label, '%d (%+d)' % (got, got - base) if got else 'BUILD FAILED'),
                  flush=True)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)


main()
