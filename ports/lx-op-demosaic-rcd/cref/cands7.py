"""Is the reciprocal lane-keyed too? `rcpps` in the SLP body, `divss` in the peeled tail.

`objdump` shows the shipped function dividing both ways, and `--dwarf=decodedline` puts the `rcpps`
at `181a4` on `rcd.c:215` inside a vectorised block while `1cea`'s `divss` sits in a scalar one. So
the estimate is the SLP body's lowering and the true division the tail's - the same structure
`rcd.c:205` has for its high pass, which P4-43 already transcribes lane-keyed.

The port applies the estimate to *every* lane of both ratio statements. This restricts it to the
loop positions the vector body covers, using the same body/tail split `cref/probe/lanephase.py`
confirmed for `rcd.c:205`.

    python cref/cands7.py            # scored by cref/ab1.py --file
"""

CUR_VH = '            s.vh[indx] = div_rcp(v_stat, v_stat + h_stat);'
KEYED_VH = """            // `rcd.c:215`. The shipped SLP body divides with `rcpps` plus one Newton step and its
            // peeled tail with `divss` (`objdump`: `181a4` is `rcpps` inside a vectorised block,
            // `1cea` is `divss` inside a scalar one), so this is lane-keyed like `rcd.c:205`.
            s.vh[indx] = if col < body_cols {
                div_rcp(v_stat, v_stat + h_stat)
            } else {
                div(v_stat, v_stat + h_stat)
            };"""

CUR_PQ = '            s.pq[indx2] = div_rcp(p_stat, p_stat + q_stat);'
KEYED_PQ = """            // `rcd.c:283`: the same lane-keyed split as `rcd.c:215`. This loop takes two
            // columns per iteration, so a `vector(4) float` body covers four of them.
            s.pq[indx2] = if indx2 - pq_start2 < pq_body {
                div_rcp(p_stat, p_stat + q_stat)
            } else {
                div(p_stat, p_stat + q_stat)
            };"""

CANDIDATES = [
    ('1.2 vh: rcpss in the body, divss in the tail', CUR_VH, KEYED_VH),
]
