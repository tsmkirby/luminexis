"""Score candidate transcriptions of one statement against the shipped oracle.

Transcribing gcc's lowering means choosing, per call site, between groupings that differ only in
the last bits. `docs/PORTING.md` forbids guessing them, so every candidate here is *measured*:
the script rewrites the port, runs the capture gate, prints the differing-lane count, and puts
the file back. A candidate that lowers the count is the lowering; one that raises it is not.

    python cref/probe/ab.py                     # the built-in candidate set
    python cref/probe/ab.py --list               # what it will try
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = CRATE + r'\src\rcd.rs'
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CANDIDATES = [
    # ---- step 4.1: P_Stat / Q_Stat grouping and the denominator order.
    # `cref/probe/forest.py` prints the scalar tail (bb 88) as
    #   P_Stat = P[indx4+1] + (P[indx2] + P[indx3])
    #   Q_Stat = (Q[indx4]   +  Q[indx2]) + Q[indx3+1]
    #   PQ_Dir = P / (Q + P)
    # which is not the source's left-associative order. The vector body (bb 82) is a separate
    # tree, so the two are tried both together and alone.
    (
        '4.1 tail+body: P=P4+(P2+P3), Q=(Q4+Q2)+Q3, den=Q+P',
        """            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);
            let q_stat = EPSSQ.max(s.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]);
            s.pq[indx2] = div(p_stat, p_stat + q_stat);""",
        """            let p_stat = EPSSQ.max(s.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3]));
            let q_stat = EPSSQ.max((s.q_cd[indx4] + s.q_cd[indx2]) + s.q_cd[indx3 + 1]);
            s.pq[indx2] = div(p_stat, q_stat + p_stat);""",
    ),
    (
        '4.1 den=Q+P only',
        """            s.pq[indx2] = div(p_stat, p_stat + q_stat);""",
        """            s.pq[indx2] = div(p_stat, q_stat + p_stat);""",
    ),
    (
        '4.1 P=P4+(P2+P3) only',
        """            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);""",
        """            let p_stat = EPSSQ.max(s.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3]));""",
    ),
    # ---- step 1.2: the V/H statistic's denominator and clamp order.
    (
        '1.2 vh = VH / (V + H)',
        """            s.vh[indx] = div(v_stat, v_stat + h_stat);""",
        """            s.vh[indx] = div(v_stat, h_stat + v_stat);""",
    ),
    # ---- step 3: the estimate denominator and the V/H estimate sums.
    (
        '3 V_Est den = S + N',
        """            let v_est = div(s_grad * n_est + n_grad * s_est, n_grad + s_grad);
            let h_est = div(w_grad * e_est + e_grad * w_est, e_grad + w_grad);""",
        """            let v_est = div(s_grad * n_est + n_grad * s_est, s_grad + n_grad);
            let h_est = div(w_grad * e_est + e_grad * w_est, w_grad + e_grad);""",
    ),
    # ---- step 4.2: the P/Q estimate denominator.
    (
        '4.2 P/Q den = se+nw / sw+ne',
        """            let p_est = div(nw_grad * se_est + se_grad * nw_est, nw_grad + se_grad);
            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, ne_grad + sw_grad);""",
        """            let p_est = div(nw_grad * se_est + se_grad * nw_est, se_grad + nw_grad);
            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, sw_grad + ne_grad);""",
    ),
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
    if '--list' in sys.argv:
        for label, old, _ in CANDIDATES:
            print('%-52s %s' % (label, 'present' if old in original else 'PATTERN ABSENT'))
        return
    base = score()
    print('baseline %d' % base)
    backup = SRC + '.ab'
    shutil.copyfile(SRC, backup)
    try:
        for label, old, new in CANDIDATES:
            if old not in original:
                print('%-52s SKIP (pattern absent)' % label)
                continue
            open(SRC, 'w').write(original.replace(old, new, 1))
            got = score()
            if got is None:
                print('%-52s build failed' % label)
                continue
            print('%-52s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)


main()
