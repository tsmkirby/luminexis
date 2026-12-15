"""Recover the association gcc gives each seven-tap high pass, from its optimized tree.

`-O3 -ffast-math` reassociates the expression, and it does not pick one association for the
whole file: each of `rcd.c`'s five call sites (`:189`, `:205`, `:209`, `:274`, `:275`) gets
whatever the chain optimizer chose for that particular sequence of SSA names. `-fdump-tree-
optimized` prints the result, so this reads it back as an expression tree over the seven taps
and prints it in a form that can be written into the source.

    gcc -O3 -ffast-math ... -fdump-tree-optimized harness.c    # (cref/build_dump.cmd)
    python cref/probe/assoc.py throwaway-harness.c.273t.optimized
"""

import re
import sys

TILE = 112  # rcd.c: `w1 = DT_RCD_TILESIZE`, `w2 = 2*w1`, `w3 = 3*w1`

# The seven taps as (row offset, column offset) in tile units of one row and one column, in
# the order the source names them.
TAPS = {
    (-3, 0): 'A3', (-1, 0): 'A1', (1, 0): 'B1', (3, 0): 'B3',
    (-2, 0): 'A2', (2, 0): 'B2', (0, 0): 'A0',
}


def main():
    path = sys.argv[1]
    text = open(path, encoding='utf-8', errors='replace').read()
    start = text.find('rcd_demosaic')
    seg = text[start:]

    # SSA definitions of the form `_N = <expr>;` inside the function body.
    defs = {}
    for m in re.finditer(r'^\s+(_\d+) = (.+);$', seg, re.M):
        defs[m.group(1)] = m.group(2).strip()
    mems = {}
    for m in re.finditer(r'^\s+(_\d+) = MEM\[\(float \*\)_256 \+ (-?\d+)B\];$', seg, re.M):
        mems[m.group(1)] = int(m.group(2))

    def expand(name, depth=0):
        if depth > 40:
            return '?'
        if name in mems:
            off = mems[name]
            col, row = off % 448, off // 448
            if col != 0 or row not in (-3, -1, 1, 3, -2, 2, 0):
                return 'X%d' % off
            return TAPS[(row, col)]
        body = defs.get(name)
        if body is None:
            return name
        m = re.match(r'^(_\d+) ([+\-*]) (_\d+|[\d.e+\-]+)$', body)
        if m:
            a = expand(m.group(1), depth + 1)
            b = expand(m.group(3), depth + 1)
            return '(%s %s %s)' % (a, m.group(2), b)
        m = re.match(r'^([\d.e+\-]+) ([+\-*]) (_\d+)$', body)
        if m:
            a = m.group(1).replace('e+0', '')
            b = expand(m.group(3), depth + 1)
            return '(%s %s %s)' % (a, m.group(2), b)
        m = re.match(r'^(_\d+) \* ([\d.e+\-]+)$', body)
        if m:
            a = expand(m.group(1), depth + 1)
            return '(%s * %s)' % (a, m.group(2).replace('e+0', ''))
        return '?(' + body[:40] + ')'

    print('Seven-tap high pass associations in %s:' % path)
    seen = []
    for m in re.finditer(r'^\s+(_\d+) = sqrf \((_\d+)\);$', seg, re.M):
        expr = expand(m.group(2))
        if expr not in seen:
            seen.append(expr)
    for i, e in enumerate(seen):
        print('  [%d] %s' % (i, e))
    print('\n%d distinct associations over %d call sites'
          % (len(seen), len(re.findall(r'= sqrf \(', seg))))


main()
