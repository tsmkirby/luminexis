"""If the reciprocal is lane-keyed, *where* is the split? One column either way matters.

`cands7.py`'s first candidate put the `divss` back for the columns past `hp7_h_body_cols` and scored
+15 - essentially neutral, but not an improvement, so the split as borrowed from `rcd.c:205` is not
right either. This walks the boundary across a few positions, and also tries the other direction
(`divss` in the body, `rcpps` in the tail), which says whether the assignment is inverted.

    python cref/cands8.py            # scored by cref/ab1.py --file
"""

CUR = '            s.vh[indx] = div_rcp(v_stat, v_stat + h_stat);'

TEMPLATE = """            s.vh[indx] = if col + {bias} < body_cols {{
                {body}(v_stat, v_stat + h_stat)
            }} else {{
                {tail}(v_stat, v_stat + h_stat)
            }};"""

CANDIDATES = []
for bias in (0, 1, 2, 4):
    CANDIDATES.append((
        'vh: rcpss body / divss tail, boundary %+d' % bias,
        CUR,
        TEMPLATE.format(bias=bias, body='div_rcp', tail='div'),
    ))
CANDIDATES.append((
    'vh: divss body / rcpss tail (inverted)',
    CUR,
    TEMPLATE.format(bias=0, body='div', tail='div_rcp'),
))
