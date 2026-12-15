"""Score the `rcpss`-plus-Newton division on the two ratio statements, one call site at a time.

`cref/probe/q41div.c` and `cref/probe/vhdiv.c` measure the form on the shipped planes in isolation
(step 4.1: 2232 -> 828, step 1.2: 4406 -> 1768 on `canon_r6`). This applies it to the port's call
sites and scores the asserted gate, which is the number P4-43 is judged by - a plane can be closer
and the gate still not move, since the gate follows the pipeline.

    python cref/cands4.py            # scored by cref/ab1.py --file
"""

VH = '            s.vh[indx] = div(v_stat, v_stat + h_stat);'
VH_RCP = '            s.vh[indx] = div_rcp(v_stat, v_stat + h_stat);'

PQ = '            s.pq[indx2] = div(p_stat, p_stat + q_stat);'
PQ_RCP = '            s.pq[indx2] = div_rcp(p_stat, p_stat + q_stat);'

CANDIDATES = [
    ('1.2 vh via rcpss+Newton', VH, VH_RCP),
    ('4.1 pq via rcpss+Newton', PQ, PQ_RCP),
]
