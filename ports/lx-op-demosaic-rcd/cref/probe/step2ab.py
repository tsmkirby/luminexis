"""Score candidate groupings of step 2's low pass against the shipped oracle.

Step 2 (`rcd.c:221-231`) is the one statement every later stage reads: it fills `lpf`, which
step 3 uses for the four cardinal estimates and which step 4.1 overwrites as `PQ_Dir`, which
step 4.2 reads. That is why a rounding difference there shows up at *every* writer - green at a
red site, the opposite colour at a red site, red and blue at a green site - which is the shape
the capture gate reports.

`cref/probe/forest.py --bb 121` prints the loop's scalar tail and `--bb 112` its SLP body. The
two are different trees, so the port has to choose; this measures which is closer.

    python cref/probe/step2ab.py
"""

import os
import re
import shutil
import subprocess

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = CRATE + r'\src\rcd.rs'
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx + W1] + s.cfa[indx - W1];
            let near_hi = s.cfa[indx + 1] + s.cfa[indx - 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];"""

CANDIDATES = [
    # gcc's scalar tail (bb 121), which is what the port writes now:
    #   ((((p[+w1+1]+p[+w1-1]) + (p[-w1+1]+p[-w1-1])) * 0.25)
    #  + (((p[+w1]+p[-w1]) + (p[+1]+p[-1])) * 0.5)) + p[0]
    ('A  tail: far(+w first), near(+w first)  [current]', CURRENT),
    # the SLP body's own pairing (bb 112): far = (a+c)+(b+d) over permuted lanes
    ('B  far(-w first), near(-w first)',
     """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];"""),
    # the source's own order, for reference: c + 0.5*near + 0.25*far
    ('C  source order: c + 0.5*near + 0.25*far',
     """            let far = (s.cfa[indx - W1 - 1]
                + s.cfa[indx - W1 + 1]
                + s.cfa[indx + W1 - 1]
                + s.cfa[indx + W1 + 1])
                * 0.25;
            let near = (s.cfa[indx - W1] + s.cfa[indx + W1] + s.cfa[indx - 1] + s.cfa[indx + 1]) * 0.5;
            s.pq[lp] = s.cfa[indx] + near + far;"""),
    # near before far
    ('D  (near + far) + c',
     """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx + W1] + s.cfa[indx - W1];
            let near_hi = s.cfa[indx + 1] + s.cfa[indx - 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (near + far) + s.cfa[indx];"""),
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
    assert CURRENT in original, 'step 2 pattern absent'
    base = score()
    print('baseline %d' % base)
    backup = SRC + '.s2'
    shutil.copyfile(SRC, backup)
    try:
        for label, new in CANDIDATES:
            open(SRC, 'w').write(original.replace(CURRENT, new, 1))
            got = score()
            if got is None:
                print('%-48s build failed' % label)
                continue
            print('%-48s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)


main()
