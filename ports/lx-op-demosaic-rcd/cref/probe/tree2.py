"""Write `rcd.c`'s seven-tap high pass in the association gcc's optimized tree shows.

`-fdump-tree-optimized` on the unmodified source with the shipped flags prints, for the
vertical pass (bb 29, `rcd.c:189`):

    _35 = cfa[indx - w3]      _48 = cfa[indx + w3]      _2929 = _35 + _48
    _52 = cfa[indx - w2]      _56 = cfa[indx + w2]      _57  = _52 + _56
    _58 = _57 * 3.0           _62 = cfa[indx]           _63  = _62 * 6.0
    _38 = cfa[indx - w1]      _43 = cfa[indx + w1]
    _2935 = _63 - _38         _2941 = _2929 - _43
    _3137 = _2935 - _58       _64   = _2941 + _3137

i.e.

    ((A3 + B3) - B1) + ((6*A0 - A1) - 3*(A2 + B2))

with `A_k` the taps towards `-w` and `B_k` towards `+w`. That is not the source's association,
which is

    (((A3 - A1) - B1) + B3) - 3*(A2 + B2) + 6*A0

and the difference is measurable: forcing the source's order (`cref/probe/hp.py`) takes the
residual against the capture from 55,062 lanes to 588,349 (before the tile-phase correction of
`cref/phaseshift_all.py` is applied, which is orthogonal to this).

    python cref/probe/tree2.py <in.c> <out.c>
"""

import sys

HELPER = '''
// --- the seven-tap high pass in gcc's association (cref/probe/tree2.py) ----------------------
// `-O3 -ffast-math` reassociates `rcd.c`'s color-difference high pass; `-fdump-tree-optimized`
// prints the tree, which is
//
//     ((A3 + B3) - B1) + ((6*A0 - A1) - 3*(A2 + B2))
//
// and not the source's own grouping. `optimize("no-fast-math")` keeps this function from being
// reassociated a second time.
__attribute__((optimize("no-fast-math"))) static inline float rcd_hp7(const float a3, const float a1,
                                                                     const float b1, const float b3,
                                                                     const float a2, const float b2,
                                                                     const float a0)
{
  const float s1 = a3 + b3;              // _2929
  const float s2 = a2 + b2;              // _57
  const float t2 = s2 * 3.0f;            // _58
  const float t3 = a0 * 6.0f;            // _63
  const float u1 = t3 - a1;              // _2935
  const float u2 = s1 - b1;              // _2941
  const float v1 = u1 - t2;              // _3137
  return u2 + v1;                        // _64
}
// --- end seven-tap high pass ----------------------------------------------------------------

'''

SUBST = [
    ('sqrf((cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3]) - 3.0f * '
     '(cfa[indx - w2] + cfa[indx + w2]) + 6.0f * cfa[indx])',
     'sqrf(rcd_hp7(cfa[indx - w3], cfa[indx - w1], cfa[indx + w1], cfa[indx + w3],\n'
     '                            cfa[indx - w2], cfa[indx + w2], cfa[indx]))'),
    ('sqrf((cfa[indx -  3] - cfa[indx -  1] - cfa[indx +  1] + cfa[indx +  3]) - 3.0f * '
     '(cfa[indx -  2] + cfa[indx +  2]) + 6.0f * cfa[indx])',
     'sqrf(rcd_hp7(cfa[indx -  3], cfa[indx -  1], cfa[indx +  1], cfa[indx +  3],\n'
     '                            cfa[indx -  2], cfa[indx +  2], cfa[indx]))'),
    ('sqrf((cfa[indx - w3 - 3] - cfa[indx - w1 - 1] - cfa[indx + w1 + 1] + cfa[indx + w3 + 3]) '
     '- 3.0f * (cfa[indx - w2 - 2] + cfa[indx + w2 + 2]) + 6.0f * cfa[indx])',
     'sqrf(rcd_hp7(cfa[indx - w3 - 3], cfa[indx - w1 - 1], cfa[indx + w1 + 1],\n'
     '                            cfa[indx + w3 + 3], cfa[indx - w2 - 2], cfa[indx + w2 + 2],\n'
     '                            cfa[indx]))'),
    ('sqrf((cfa[indx - w3 + 3] - cfa[indx - w1 + 1] - cfa[indx + w1 - 1] + cfa[indx + w3 - 3]) '
     '- 3.0f * (cfa[indx - w2 + 2] + cfa[indx + w2 - 2]) + 6.0f * cfa[indx])',
     'sqrf(rcd_hp7(cfa[indx - w3 + 3], cfa[indx - w1 + 1], cfa[indx + w1 - 1],\n'
     '                            cfa[indx + w3 - 3], cfa[indx - w2 + 2], cfa[indx + w2 - 2],\n'
     '                            cfa[indx]))'),
]


def main():
    src, dst = sys.argv[1], sys.argv[2]
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')
    anchor = 'static inline float _safe_in(float a, float scale)\n{\n  return fmaxf(0.0f, a) * scale;\n}\n'
    assert anchor in text
    text = text.replace(anchor, anchor + HELPER, 1)
    counts = []
    for old, new in SUBST:
        counts.append(text.count(old))
        text = text.replace(old, new)
    assert counts == [2, 1, 1, 1], counts
    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst)


main()
