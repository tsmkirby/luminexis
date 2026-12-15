"""Print `rcd_demosaic._omp_fn.0` as arithmetic trees over tile taps, block by block.

`-O3 -ffast-math` reassociates and vectorises, so each statement computes a specific binary
tree, and a vectorised statement gets a *different* tree in its 4-lane body, its 2-lane body and
its scalar tail. This resolves the GIMPLE to trees whose leaves are memory references named by
their byte offset from the loop's own base pointer, which is what a transcription needs.

    python cref/probe/atoms.py 96           # one block
    python cref/probe/atoms.py 80 100       # a range
    python cref/probe/atoms.py --index      # which block names each intermediate
    python cref/probe/atoms.py --raw 96     # unresolved GIMPLE

Memory references appear as `m[+kB]` (scalar) or `v4[+kB]` (four-float vector): the offset is in
bytes from whatever pointer the block hoisted, and the block's own index expressions are
printed alongside so the offset can be related to the source's `indx - w1 - 1`.
"""

import os
import re
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DUMP = os.path.join(CRATE, 'cref', 'probe', 'tu.optimized')
FN = 'rcd_demosaic._omp_fn.0'

BB_RE = re.compile(r'^  <bb (\d+)>')
DEF_RE = re.compile(r'^(\S+)\s*=\s*(.+);$')
DEBUG_RE = re.compile(r'^\s+# DEBUG (\w+) => (.+)$')
BIN_RE = re.compile(r'^(\S+) ([-+*/]) (\S+)$')
SC_MEM = re.compile(r'MEM\[\(float \*\)\S+?((?: \+ -?\d+B)?)\]')
VEC_MEM = re.compile(r'MEM <vector\((\d+)\) float> \[\(float \*\)\S+?((?: \+ -?\d+B)?)\]')

CONST = {
    '1.00000001335143196001808973960578441619873046875e-10': 'EPSSQ',
    '9.99999974737875163555145263671875e-6': 'EPS',
    '5.0000000000000000000000000000000000000000e-1': 'HALF',
    '2.5000000000000000000000000000000000000000e-1': 'QUARTER',
    '3.0e+0': '3', '6.0e+0': '6', '2.0e+0': '2', '1.0e+0': '1', '0.0': '0',
}


def tidy_mem(text):
    text = VEC_MEM.sub(lambda m: 'v%s[%s]' % (m.group(1), m.group(2).replace(' ', '').replace('+-', '-')
                                              if m.group(2) else '0'), text)
    text = SC_MEM.sub(lambda m: 'm[%s]' % (m.group(1).replace(' ', '').replace('+-', '-')
                                           if m.group(1) else '0'), text)
    return text


def function_lines():
    lines = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
    start = next(i for i, l in enumerate(lines)
                 if l.startswith(';; Function ') and '(%s,' % FN in l)
    for j in range(start + 1, len(lines)):
        if lines[j].startswith(';; Function '):
            return lines[start + 1:j]
    return lines[start + 1:]


def blocks(lines):
    out, cur = [], None
    for l in lines:
        m = BB_RE.match(l)
        if m:
            cur = {'id': int(m.group(1)), 'lines': []}
            out.append(cur)
        elif cur is not None:
            cur['lines'].append(l)
    return out


def main():
    lines = function_lines()
    bbs = blocks(lines)
    if sys.argv[1] == '--index':
        for b in bbs:
            names = [m.group(1) for m in (DEBUG_RE.match(l) for l in b['lines']) if m]
            if names:
                print('<bb %-4d %s>' % (b['id'], ' '.join(dict.fromkeys(names))))
        return
    raw = '--raw' in sys.argv
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    lo = int(args[0])
    hi = int(args[1]) if len(args) > 1 else lo
    for b in bbs:
        if not (lo <= b['id'] <= hi):
            continue
        print('\n===== <bb %d> =====' % b['id'])
        defs = {}
        for l in b['lines']:
            m = DEF_RE.match(l.strip())
            if m:
                defs[m.group(1)] = m.group(2).strip()

        def render(text, depth=0, seen=()):
            text = text.strip()
            if depth > 40 or text in seen:
                return text
            if text in CONST:
                return CONST[text]
            if text.startswith('MEM') or text.startswith('{'):
                return tidy_mem(text)
            body = defs.get(text)
            if body is None:
                return text
            body = tidy_mem(body)
            m = BIN_RE.match(body)
            if m and not m.group(1).startswith('.'):
                return '(%s %s %s)' % (render(m.group(1), depth + 1, seen + (text,)), m.group(2),
                                       render(m.group(3), depth + 1, seen + (text,)))
            return body

        for l in b['lines']:
            s = l.strip()
            if not s:
                continue
            if raw:
                print('  ' + s)
                continue
            m = DEBUG_RE.match(l)
            if m:
                ssa = m.group(2).strip()
                if re.match(r'^(\w+_[\d.]+|_\d+|vect_[\w.]+)$', ssa):
                    print('# %-22s %s' % (m.group(1), render(ssa)))
                continue
            if s.startswith('#'):
                continue
            m = DEF_RE.match(s)
            if m:
                print('%-30s = %s' % (m.group(1), render(m.group(2))))
            elif s.startswith(('if', 'goto', 'return')):
                print(s)


main()
