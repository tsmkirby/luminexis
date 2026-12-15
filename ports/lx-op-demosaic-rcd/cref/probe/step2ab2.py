"""Score candidate pairings of step 2's low pass, body and tail separately.

`cref/probe/forest.py --raw --bb 112` is the SLP body of `rcd.c:221-231` and `--bb 121` its scalar
tail, and they are **different trees**:

```text
body  far  = (a + b) + (c + d)      near = (e + f) + (g + h)     lpf = ((far*0.25 + near*0.5)) + c0
tail  far  = (p + q) + (r + s)      near = (t + u) + (v + w)     lpf = ((far + near) + c0)
```

so which tree a column gets is again a function of its position in the loop, and the loop is the
one every later stage reads (`lpf` becomes `PQ_Dir` in step 4.1). This measures the body's tap
pairing against the port's current (tail) one, and the phase of the body/tail split.

    python cref/probe/step2ab2.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx + W1] + s.cfa[indx - W1];
            let near_hi = s.cfa[indx + 1] + s.cfa[indx - 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];"""

CANDIDATES = {
    'A cur': CURRENT,
    'B near(-w1,+w1)(-1,+1)': """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];""",
    'E far(-w1+1,+w1-1)(-w1-1,+w1+1)': """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx + W1 - 1];
            let far_hi = s.cfa[indx - W1 - 1] + s.cfa[indx + W1 + 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];""",
    'F far(-w1-1,+w1+1)(-w1+1,+w1-1)': """            let far_lo = s.cfa[indx - W1 - 1] + s.cfa[indx + W1 + 1];
            let far_hi = s.cfa[indx - W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (far + near) + s.cfa[indx];""",
    'G far(-w1+1,-w1-1)(+w1+1,+w1-1) near(-w1,+w1)(-1,+1)': """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx - W1 - 1];
            let far_hi = s.cfa[indx + W1 + 1] + s.cfa[indx + W1 - 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (near + far) + s.cfa[indx];""",
    'H far(-w1+1,+w1-1)+(-w1-1,+w1+1) near(-w1,+w1)(-1,+1)': """            let far_lo = s.cfa[indx - W1 + 1] + s.cfa[indx + W1 - 1];
            let far_hi = s.cfa[indx - W1 - 1] + s.cfa[indx + W1 + 1];
            let far = (far_lo + far_hi) * 0.25;
            let near_lo = s.cfa[indx - W1] + s.cfa[indx + W1];
            let near_hi = s.cfa[indx - 1] + s.cfa[indx + 1];
            let near = (near_lo + near_hi) * 0.5;
            s.pq[lp] = (near + far) + s.cfa[indx];""",
}


def score():
    dump = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
    subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                   cwd=CRATE, capture_output=True)
    p = subprocess.run([sys.executable, os.path.join(CRATE, 'cref', 'score.py'), dump, '--frame'],
                       cwd=CRATE, capture_output=True, text=True)
    for line in p.stdout.splitlines():
        if line.startswith('TOTAL'):
            return int(line.split()[1])
    return None


def main():
    original = open(SRC).read()
    assert CURRENT in original, 'step 2 pattern absent'
    backup = SRC + '.s2'
    shutil.copyfile(SRC, backup)
    try:
        base = score()
        print('baseline %d' % base)
        for label, body in CANDIDATES.items():
            if body == CURRENT:
                continue
            open(SRC, 'w').write(original.replace(CURRENT, body, 1))
            got = score()
            print('%-62s %8s' % (label, '%d (%+d)' % (got, got - base) if got else 'FAILED'))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)
        score()


main()
