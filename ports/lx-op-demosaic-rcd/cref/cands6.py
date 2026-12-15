"""One Newton step or two? Score the refinement count on the two ratio statements.

`cref/probe/q41div.c` measured one step as the best single form on the shipped planes (828 vs 880
for two on `canon_r6`), which matches the object: `181a4` is followed by exactly one
`2r - d*r*r` sequence. This confirms it end-to-end at the call sites, since the gate follows the
whole pipeline rather than one plane.

    python cref/cands6.py            # scored by cref/ab1.py --file
"""

DIV_RCP_1 = """fn div_rcp(a: f32, b: f32) -> f32 {
    let r = crate::rcp_table::rcpss(b);
    a * crate::rcp_table::newton(b, r)
}"""

DIV_RCP_2 = """fn div_rcp(a: f32, b: f32) -> f32 {
    let r = crate::rcp_table::rcpss(b);
    let r2 = crate::rcp_table::newton(b, r);
    a * crate::rcp_table::newton(b, r2)
}"""

CANDIDATES = [
    ('two Newton steps', DIV_RCP_1, DIV_RCP_2),
]
