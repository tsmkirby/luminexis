"""Rewrite `rcd.c`'s seven-tap high pass in gcc's own optimized-tree association.

`-O3 -ffast-math` reassociates

    (cfa[-3] - cfa[-1] - cfa[+1] + cfa[+3]) - 3*(cfa[-2] + cfa[+2]) + 6*cfa[0]

into a specific tree. `-fdump-tree-optimized` on the unmodified source (`cref/harness.c`,
shipped flags) prints it:

    _97   = _52 + _56;              // cfa[-2] + cfa[+2]
    _98   = _97 * 3.0e+0;
    _103  = _62 * 6.0e+0;           // 6 * cfa[0]
    _3494 = _103 + _35;             //      + cfa[-3]
    _3473 = _88 - _38;              // cfa[+3] - cfa[-1]
    _2923 = _78 + _98;              // cfa[-1] + 3*(cfa[-2] + cfa[+2])
    _3487 = _3473 - _2923;          // (cfa[+3] - cfa[-1]) - that
    _104  = _3487 + _3494;          //                + (6*cfa[0] + cfa[-3])

which is a different association from the source's, and the source's is measurably wrong:
forcing it (see `cref/probe/hp.py`) takes the residual against the capture from 55,062 lanes
to 588,349. This script writes gcc's tree into the source so the port can adopt it.

    python cref/probe/tree.py <in.c> <out.c>
"""

import sys

HELPER = '''
// --- the seven-tap high pass in gcc's optimized-tree association (cref/probe/tree.py) -------
// `-O3 -ffast-math` on this source reassociates the expression to the tree printed by
// `-fdump-tree-optimized`; `cref/probe/hp.py` shows the source's own association leaves 588,349
// lanes differing from the capture against this association's 55,062. `optimize("no-fast-math")`
// keeps gcc from reassociating it a second time.
__attribute__((optimize("no-fast-math"))) static inline float rcd_hp7(const float a3, const float a1,
                                                                     const float b1, const float b3,
                                                                     const float a2, const float b2,
                                                                     const float a0)
{
  const float t1 = b3 - a1;          // cfa[+3] - cfa[-1]
  const float t2 = a1 + 3.0f * (a2 + b2);  // cfa[-1] + 3*(cfa[-2] + cfa[+2])
  const float t3 = 6.0f * a0 + a3;   // 6*cfa[0] + cfa[-3]
  return (t1 - t2) + t3;
}
// --- end seven-tap high pass ----------------------------------------------------------------

'''


def main():
    src, dst = sys.argv[1], sys.argv[2]
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')
    anchor = 'static inline float _safe_in(float a, float scale)\n{\n  return fmaxf(0.0f, a) * scale;\n}\n'
    assert anchor in text
    text = text.replace(anchor, anchor + HELPER, 1)

    subs = [
        ('sqrf((cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3]) - 3.0f * '
         '(cfa[indx - w2] + cfa[indx + w2]) + 6.0f * cfa[indx])',
         'sqrf(rcd_hp7(cfa[indx - w3], cfa[indx - w1], cfa[indx + w1], cfa[indx + w3],\n'
         '                        cfa[indx - w2], cfa[indx + w2], cfa[indx]))'),
        ('sqrf((cfa[indx -  3] - cfa[indx -  1] - cfa[indx +  1] + cfa[indx +  3]) - 3.0f * '
         '(cfa[indx -  2] + cfa[indx +  2]) + 6.0f * cfa[indx])',
         'sqrf(rcd_hp7(cfa[indx -  3], cfa[indx -  1], cfa[indx +  1], cfa[indx +  3],\n'
         '                        cfa[indx -  2], cfa[indx +  2], cfa[indx]))'),
        ('sqrf((cfa[indx - w3 - 3] - cfa[indx - w1 - 1] - cfa[indx + w1 + 1] + cfa[indx + w3 + 3]) '
         '- 3.0f * (cfa[indx - w2 - 2] + cfa[indx + w2 + 2]) + 6.0f * cfa[indx])',
         'sqrf(rcd_hp7(cfa[indx - w3 - 3], cfa[indx - w1 - 1], cfa[indx + w1 + 1],\n'
         '                        cfa[indx + w3 + 3], cfa[indx - w2 - 2], cfa[indx + w2 + 2],\n'
         '                        cfa[indx]))'),
        ('sqrf((cfa[indx - w3 + 3] - cfa[indx - w1 + 1] - cfa[indx + w1 - 1] + cfa[indx + w3 - 3]) '
         '- 3.0f * (cfa[indx - w2 + 2] + cfa[indx + w2 - 2]) + 6.0f * cfa[indx])',
         'sqrf(rcd_hp7(cfa[indx - w3 + 3], cfa[indx - w1 + 1], cfa[indx + w1 - 1],\n'
         '                        cfa[indx + w3 - 3], cfa[indx - w2 + 2], cfa[indx + w2 - 2],\n'
         '                        cfa[indx]))'),
    ]
    counts = []
    for old, new in subs:
        counts.append(text.count(old))
        text = text.replace(old, new)
    assert counts == [2, 1, 1, 1], counts
    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst)


main()
