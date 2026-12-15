"""Candidate step-1.2 / 4.1 / 4.2 / 4.3 groupings, each scored by the gate.

Read from `cref/probe/forest.py`:

- `--raw --bb 127` (step 1.2's SLP body): `V_Stat = V2 + (V1 + V0)`, `H_Stat = h[-2] + (h[-3] + h[-4])`,
  and **`VH_Dir = V_Stat / (H_Stat + V_Stat)`** - the denominator's addends in that order.
- `--raw --bb 131` (the 2-wide epilogue) and `--bb 133` (the scalar tail) carry the same shape.
- `--raw --bb 82` (step 4.1's SLP body): `Q_Stat` is `(Q_a + Q_b) + Q_c` and the denominator is
  `Q_Stat + P_Stat`; `--bb 88`/`--bb 90` (its tail) agree.

The port writes `V/(V+H)` and `P/(P+Q)`, so both denominators are candidates. `docs/PORTING.md`
forbids choosing by reading, so every one is scored and the table is the evidence.
"""

CANDIDATES = [
    # ---- step 1.2: the ratio's denominator order.
    ('1.2 vh = V/(H+V)',
     '            s.vh[indx] = div(v_stat, v_stat + h_stat);',
     '            s.vh[indx] = div(v_stat, h_stat + v_stat);'),
    # ---- step 4.1: the ratio's denominator order.
    ('4.1 pq = P/(Q+P)',
     '            s.pq[indx2] = div(p_stat, p_stat + q_stat);',
     '            s.pq[indx2] = div(p_stat, q_stat + p_stat);'),
    # ---- step 4.1: P_Stat's three-term grouping (`P4 + (P2 + P3)` in bb 82/88/90).
    ('4.1 P = P4+(P2+P3)',
     '            let p_stat = EPSSQ.max(s.p_cd[indx3] + s.p_cd[indx2] + s.p_cd[indx4 + 1]);',
     '            let p_stat = EPSSQ.max(s.p_cd[indx4 + 1] + (s.p_cd[indx2] + s.p_cd[indx3]));'),
    # ---- step 4.1: Q_Stat's grouping (`(Q4 + Q2) + Q3+1` in bb 88).
    ('4.1 Q = (Q4+Q2)+Q3',
     '            let q_stat = EPSSQ.max(s.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]);',
     '            let q_stat = EPSSQ.max((s.q_cd[indx4] + s.q_cd[indx2]) + s.q_cd[indx3 + 1]);'),
    # ---- step 4.1: `(Q3+1 + Q4) + Q2`, the order bb 90's peeled copy prints.
    ('4.1 Q = (Q3+Q4)+Q2',
     '            let q_stat = EPSSQ.max(s.q_cd[indx3 + 1] + s.q_cd[indx2] + s.q_cd[indx4]);',
     '            let q_stat = EPSSQ.max((s.q_cd[indx3 + 1] + s.q_cd[indx4]) + s.q_cd[indx2]);'),
    # ---- step 3: the V/H estimate denominators (`S+N`, `E+W` in bb 101).
    ('3 V_Est den = S+N',
     '            let v_est = div(s_grad * n_est + n_grad * s_est, n_grad + s_grad);\n'
     '            let h_est = div(w_grad * e_est + e_grad * w_est, e_grad + w_grad);',
     '            let v_est = div(s_grad * n_est + n_grad * s_est, s_grad + n_grad);\n'
     '            let h_est = div(w_grad * e_est + e_grad * w_est, w_grad + e_grad);'),
    # ---- step 4.2: the P/Q estimate denominators (`SE+NW`, `SW+NE` in bb 74).
    ('4.2 P/Q den = se+nw / sw+ne',
     '            let p_est = div(nw_grad * se_est + se_grad * nw_est, nw_grad + se_grad);\n'
     '            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, ne_grad + sw_grad);',
     '            let p_est = div(nw_grad * se_est + se_grad * nw_est, se_grad + nw_grad);\n'
     '            let q_est = div(ne_grad * sw_est + sw_grad * ne_est, sw_grad + ne_grad);'),
    # ---- step 4.3: the estimate denominators (`S+N`, `E+W` in bb 67).
    ('4.3 V/H_Est den = S+N / E+W',
     '                let v_est = div(n_grad * s_est + s_grad * n_est, n_grad + s_grad);\n'
     '                let h_est = div(e_grad * w_est + w_grad * e_est, e_grad + w_grad);',
     '                let v_est = div(n_grad * s_est + s_grad * n_est, s_grad + n_grad);\n'
     '                let h_est = div(e_grad * w_est + w_grad * e_est, w_grad + e_grad);'),
]
