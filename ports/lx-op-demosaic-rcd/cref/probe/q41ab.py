"""Score candidate groupings of step 4.1's `Q_Stat` against the shipped oracle.

`cref/probe/forest.py --raw --bb 88` (step 4.1's scalar peeled iteration) prints

```text
_P = P[indx3] + P[indx2]      then   P_Stat = P[indx4+1] + _P
_Q = Q[indx4] + Q[indx2]      then   Q_Stat = _Q + Q[indx3+1]
```

The port writes both as the source does, left-associatively. For `P_Stat` the two agree exactly
(`P2 + P3` and `P3 + P2` are the same sum, and adding `P4` to it on either side is too), but for
`Q_Stat` they do not: `(Q4 + Q2) + Q3` versus `((Q3 + Q2) + Q4)`. This measures each.

    python cref/probe/q41ab.py
"""

import os
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);
            let q_stat = EPSSQ.max(s.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]);
            s.pq[indx2] = div(p_stat, p_stat + q_stat);"""

CANDIDATES = {
    'Q: (Q4+Q2)+Q3': CURRENT.replace(
        's.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]',
        '(s.q_cd[indx4] + s.q_cd[indx2]) + s.q_cd[indx3 + 1]'),
    'P: P4+(P2+P3)': CURRENT.replace(
        's.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]',
        's.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3])'),
    'both': CURRENT.replace(
        's.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]',
        's.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3])').replace(
        's.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]',
        '(s.q_cd[indx4] + s.q_cd[indx2]) + s.q_cd[indx3 + 1]'),
    'both + den Q+P': CURRENT.replace(
        's.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]',
        's.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3])').replace(
        's.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]',
        '(s.q_cd[indx4] + s.q_cd[indx2]) + s.q_cd[indx3 + 1]').replace(
        'div(p_stat, p_stat + q_stat)', 'div(p_stat, q_stat + p_stat)'),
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
    assert CURRENT in original, 'step 4.1 pattern absent'
    backup = SRC + '.q41'
    shutil.copyfile(SRC, backup)
    try:
        base = score()
        print('baseline %d' % base)
        for label, body in CANDIDATES.items():
            open(SRC, 'w').write(original.replace(CURRENT, body, 1))
            got = score()
            print('%-24s %8s' % (label, '%d (%+d)' % (got, got - base) if got else 'FAILED'))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)
        score()


main()
