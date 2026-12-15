"""Patch a copy of darktable's `rcd.c` so the seven-tap high pass is evaluated in a chosen
association, with gcc's own reassociation suppressed.

The measurement this feeds: `-fno-associative-math` gives *exactly* the port's 2,435,533
differing lanes, and `-fno-reciprocal-math` changes nothing, so the whole capture gap is the
reassociation of

    (cfa[-3] - cfa[-1] - cfa[-1'] + cfa[+3]) - 3*(cfa[-2] + cfa[+2]) + 6*cfa[0]

and nothing else. This script writes that expression in a named order inside a helper marked
`optimize("no-fast-math")`, so the order in the source is the order emitted, and each name can
be measured against the capture end to end.

    python cref/probe/hp.py <in.c> <out.c> <order-name>
"""

import sys

# Each candidate is the same value in a different association. The source's own order is
# `((((A - B) - C) + D) - 3*(E + F)) + 6*G`.
ORDERS = {
    'source': '((((A - B) - C) + D) - 3.0f * (E + F)) + 6.0f * G',
    'pair': '((A + D) - (B + C)) - 3.0f * (E + F) + 6.0f * G',
    'pair_then': '(((A + D) - (B + C)) - 3.0f * (E + F)) + 6.0f * G',
    'minus_const': '(((A + D) - (B + C)) + 6.0f * G) - 3.0f * (E + F)',
    'const_first': '(6.0f * G - 3.0f * (E + F)) + ((A + D) - (B + C))',
    'factor3': '((A + D) - (B + C)) + 3.0f * (2.0f * G - (E + F))',
    'factor3b': '3.0f * (2.0f * G - (E + F)) + ((A + D) - (B + C))',
    'ab_cd': '((A - C) + (D - B)) - 3.0f * (E + F) + 6.0f * G',
    'sq_parts': '(((A + D) - (B + C)) + 6.0f * G) + (-3.0f * (E + F))',
}

HELPER = '''
// --- seven-tap high pass in a chosen association (cref/probe/hp.py) ---------------------------
// `rcd.c:189`, `:205`, `:209`, `:274` and `:275`. `optimize("no-fast-math")` keeps gcc from
// reassociating what is written here, so an association can be measured rather than guessed.
__attribute__((optimize("no-fast-math"))) static inline float rcd_hp7(const float A, const float B,
                                                                     const float C, const float D,
                                                                     const float E, const float F,
                                                                     const float G)
{
  return ORDER_EXPR;
}
// --- end seven-tap high pass -----------------------------------------------------------------

'''


def rewrite(text, order):
    expr = ORDERS[order]
    helper = HELPER.replace('ORDER_EXPR', expr)
    anchor = 'static inline float _safe_in(float a, float scale)\n{\n  return fmaxf(0.0f, a) * scale;\n}\n'
    assert anchor in text
    text = text.replace(anchor, anchor + helper, 1)

    # Step 1.1 / 1.2: three call sites, all `sqrf((cfa[i-3w] - cfa[i-w] - cfa[i+w] + cfa[i+3w])
    # - 3*(cfa[i-2w] + cfa[i+2w]) + 6*cfa[i])`.
    old_v = ('sqrf((cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3]) - 3.0f * '
             '(cfa[indx - w2] + cfa[indx + w2]) + 6.0f * cfa[indx])')
    new_v = ('sqrf(rcd_hp7(cfa[indx - w3], cfa[indx - w1], cfa[indx + w1], cfa[indx + w3],\n'
             '                            cfa[indx - w2], cfa[indx + w2], cfa[indx]))')
    assert text.count(old_v) == 2, text.count(old_v)
    text = text.replace(old_v, new_v)

    old_h = ('sqrf((cfa[indx -  3] - cfa[indx -  1] - cfa[indx +  1] + cfa[indx +  3]) - 3.0f * '
             '(cfa[indx -  2] + cfa[indx +  2]) + 6.0f * cfa[indx])')
    new_h = ('sqrf(rcd_hp7(cfa[indx -  3], cfa[indx -  1], cfa[indx +  1], cfa[indx +  3],\n'
             '                            cfa[indx -  2], cfa[indx +  2], cfa[indx]))')
    assert text.count(old_h) == 1
    text = text.replace(old_h, new_h)

    old_p = ('sqrf((cfa[indx - w3 - 3] - cfa[indx - w1 - 1] - cfa[indx + w1 + 1] + cfa[indx + w3 + 3]) '
             '- 3.0f * (cfa[indx - w2 - 2] + cfa[indx + w2 + 2]) + 6.0f * cfa[indx])')
    new_p = ('sqrf(rcd_hp7(cfa[indx - w3 - 3], cfa[indx - w1 - 1], cfa[indx + w1 + 1],\n'
             '                            cfa[indx + w3 + 3], cfa[indx - w2 - 2], cfa[indx + w2 + 2],\n'
             '                            cfa[indx]))')
    assert text.count(old_p) == 1
    text = text.replace(old_p, new_p)

    old_q = ('sqrf((cfa[indx - w3 + 3] - cfa[indx - w1 + 1] - cfa[indx + w1 - 1] + cfa[indx + w3 - 3]) '
             '- 3.0f * (cfa[indx - w2 + 2] + cfa[indx + w2 - 2]) + 6.0f * cfa[indx])')
    new_q = ('sqrf(rcd_hp7(cfa[indx - w3 + 3], cfa[indx - w1 + 1], cfa[indx + w1 - 1],\n'
             '                            cfa[indx + w3 - 3], cfa[indx - w2 + 2], cfa[indx + w2 - 2],\n'
             '                            cfa[indx]))')
    assert text.count(old_q) == 1
    text = text.replace(old_q, new_q)
    return text


def main():
    src, dst, order = sys.argv[1], sys.argv[2], sys.argv[3]
    if order == 'list':
        print(' '.join(sorted(ORDERS)))
        return
    text = open(src, 'rb').read().decode('utf-8')
    crlf = '\r\n' in text
    text = text.replace('\r\n', '\n')
    text = rewrite(text, order)
    if crlf:
        text = text.replace('\n', '\r\n')
    open(dst, 'wb').write(text.encode('utf-8'))
    print('wrote', dst, order)


main()
