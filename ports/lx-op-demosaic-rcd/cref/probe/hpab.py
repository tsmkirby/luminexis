"""Score candidate associations of the seven-tap high pass against the shipped oracle.

`cref/probe/forest.py --sqrf` shows gcc's tree at each of the twelve call sites. They are not all
the same: the peeled scalar tails of step 1.2 (`bb 144/147/151/152`) and the SLP body
(`bb 141`, four lanes, one tree per lane) differ from the single tree the vertical passes get.
Because `VH_Dir` comes out of step 1.2 and feeds step 3 and step 4.3, an error there shows up
uniformly at every writer - which is the shape of the residual the capture gate reports.

This measures which scalar association is closest, so the choice is evidence rather than a guess.
Each candidate is a complete `hp7` body, applied to both `hp7_h` and `hp7_v`.

    python cref/probe/hpab.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = CRATE + r'\src\rcd.rs'
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """    let s_outer = a3 + b3;
    let s_inner = a2 + b2;
    let t_scale = s_inner * 3.0;
    let t_centre = a0 * 6.0;
    let u_centre = t_centre - a1;
    let u_outer = s_outer - b1;
    let v = u_centre - t_scale;
    u_outer + v"""

# Every candidate names the same taps; only the grouping differs. `p..s` are a3,a1,b1,b3 and
# `t,u,v` are a2,b2,a0, matching the source's expression left to right.
CANDIDATES = [
    ('A  ((a3+b3)-b1)+((6a0-a1)-3(a2+b2))', CURRENT),
    ('B  ((a3+b3)-a1)+((6a0-a2)-3(b1+b2))',
     """    let s_outer = a3 + b3;
    let u_centre = a0 * 6.0 - a2;
    let s_inner = b1 + b2;
    let t_scale = s_inner * 3.0;
    let u_outer = s_outer - a1;
    let v = u_centre - t_scale;
    u_outer + v"""),
    ('C  ((6a0-a1)-b1)+((a3+b3)-3(a2+b2))',
     """    let u_centre = a0 * 6.0 - a1;
    let u_outer = u_centre - b1;
    let s_outer = a3 + b3;
    let s_inner = a2 + b2;
    let t_scale = s_inner * 3.0;
    let v = s_outer - t_scale;
    u_outer + v"""),
    ('D  ((6a0+(a3+b3))-((3(a1+b1))+(a2+b2)))',
     """    let centre = a0 * 6.0;
    let outer = a3 + b3;
    let sum = centre + outer;
    let near = a1 + b1;
    let scaled_near = near * 3.0;
    let far = a2 + b2;
    let sub = scaled_near + far;
    sum - sub"""),
    ('E  (((a3-a1)-b1)+b3)-3(a2+b2)+6a0  (source order)',
     """    let a = a3 - a1;
    let b = a - b1;
    let c = b + b3;
    let d = a2 + b2;
    let e = d * 3.0;
    let f = c - e;
    f + a0 * 6.0"""),
]


def score():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def main():
    original = open(SRC).read()
    assert CURRENT in original
    base = score()
    print('baseline %d' % base)
    backup = SRC + '.hp'
    shutil.copyfile(SRC, backup)
    try:
        for label, body in CANDIDATES:
            open(SRC, 'w').write(original.replace(CURRENT, body, 1))
            got = score()
            if got is None:
                print('%-46s build failed' % label)
                continue
            print('%-46s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)


main()
