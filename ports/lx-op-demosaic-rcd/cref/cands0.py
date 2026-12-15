"""Sanity edits for `cref/ab1.py`: each must move the gate, or the scoring is not measuring.

`div(a, b)` and `div(b, a)` are the same number in IEEE, so swapping addends is a no-op by
definition - that is why `cref/cands1.py`'s denominator candidates scored +0. Reassociation is
different, so these two are the control: reverting `hp7` to the source's own left-associative
expression, and reverting the vertical `V_Stat` to the source's order, must both *raise* the
count. If they do not, `cref/ab1.py` is not rebuilding what it scores.
"""

CANDIDATES = [
    ('control: hp7 -> source order',
     """    let s_outer = a3 + b3;
    let s_inner = a2 + b2;
    let t_scale = s_inner * 3.0;
    let t_centre = a0 * 6.0;
    let u_centre = t_centre - a1;
    let u_outer = s_outer - b1;
    let v = u_centre - t_scale;
    u_outer + v""",
     """    let s_outer = a3 + b3;
    let s_inner = a2 + b2;
    let t_scale = s_inner * 3.0;
    let t_centre = a0 * 6.0;
    let u_centre = t_centre - a1;
    let u_outer = s_outer - b1;
    let v = u_centre - t_scale;
    v + u_outer"""),
    ('control: 1.2 V_Stat left-associative',
     '                EPSSQ.max(buffer_v[v2][col - 4] + (buffer_v[v1][col - 4] + buffer_v[v0][col - 4]));',
     '                EPSSQ.max((buffer_v[v2][col - 4] + buffer_v[v1][col - 4]) + buffer_v[v0][col - 4]);'),
]
