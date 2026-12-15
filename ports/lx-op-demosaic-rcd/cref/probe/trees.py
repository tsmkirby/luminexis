"""Print the resolved arithmetic tree of every named intermediate, and every `sqrf` argument.

This is the transcription worksheet: `-O3 -ffast-math` on the shipped translation unit leaves
a specific parenthesisation at each statement, and the port has to write that parenthesisation
out. Two tables are produced:

- one line per `# DEBUG <name>` intermediate, resolved to loads named in the source's own
  `w1`/`w2`/`w3` vocabulary;
- one line per `sqrf` argument (the five seven-tap high passes, at rcd.c:189, 205, 209, 274, 275),
  which is the statement the task's "reassociated sums" are mostly about.

    python cref/probe/trees.py            # everything
    python cref/probe/trees.py --sqrf     # the high passes only
"""

import os
import re
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DUMP = os.path.join(CRATE, 'cref', 'probe', 'tu.optimized')
FN = 'rcd_demosaic._omp_fn.0'

W = 112
DEF_RE = re.compile(r'^(\S+)\s*=\s*(.+);$')
DEBUG_RE = re.compile(r'^\s+# DEBUG (\w+) => (.+)$')
BIN_RE = re.compile(r'^(\S+) ([-+*/]) (\S+)$')
VEC_MEM_RE = re.compile(r'^MEM <vector\((\d+)\) float> \[\(float \*\)\S*?(?: \+ (\S+?)B)?\] ?(?:(\+\s*-?\d+B))?$')
SC_MEM_RE = re.compile(r'^MEM\[\(float \*\)\S*?(?: \+ (\S+?)B)?\]$')

CONST = {
    '1.00000001335143196001808973960578441619873046875e-10': 'EPSSQ',
    '9.99999974737875163555145263671875e-6': 'EPS',
    '5.0000000000000000000000000000000000000000e-1': '0.5',
    '2.5000000000000000000000000000000000000000e-1': '0.25',
    '3.0e+0': '3',
    '6.0e+0': '6',
    '2.0e+0': '2',
    '1.0e+0': '1',
    '0.0': '0',
}


def tapname(n):
    """Name a float offset from the tile-base pointer as the source's `w1`-relative tap."""
    if n == 0:
        return 'c[0]'
    k, r = divmod(n, W)
    if r:
        return 'c[%+d*w1%+d]' % (k, r)
    return 'c[%+d*w1]' % k


def off(text):
    if not text:
        return 0
    return int(text.replace('B', '').replace('+', '').strip()) // 4


def function_lines():
    lines = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
    start = None
    for i, l in enumerate(lines):
        if l.startswith(';; Function ') and '(%s,' % FN in l:
            start = i
            break
    if start is None:
        raise SystemExit('no function')
    for j in range(start + 1, len(lines)):
        if lines[j].startswith(';; Function '):
            return lines[start:j]
    return lines[start:]


def collect(lines):
    defs, debugs, sqrfs = {}, {}, []
    for l in lines:
        m = DEBUG_RE.match(l)
        if m:
            debugs.setdefault(m.group(1), []).append(m.group(2).strip())
            continue
        s = l.strip()
        if 'sqrf (' in s and '=' in s:
            sqrfs.append((s.split('=')[0].strip(), s[s.index('sqrf (') + 6:].rstrip(';').rstrip(')')))
            continue
        m = DEF_RE.match(s)
        if m:
            defs[m.group(1)] = m.group(2).strip()
    return defs, debugs, sqrfs


def render(text, defs, depth=0, seen=()):
    if depth > 60 or text in seen:
        return text
    text = text.strip()
    if text in CONST:
        return CONST[text]
    m = VEC_MEM_RE.match(text)
    if m:
        third = m.group(3).replace(' ', '') if m.group(3) else None
        return 'v%d:%s' % (int(m.group(1)), tapname(off(m.group(2)) + off(third)))
    m = SC_MEM_RE.match(text)
    if m:
        return tapname(off(m.group(1)))
    if text.startswith('{'):
        return '{%d lanes of %s}' % (text.count(',') + 1, render(text.strip('{} ').split(',')[0], defs))
    body = defs.get(text)
    if body is None:
        return text
    m = BIN_RE.match(body)
    if m and not m.group(1).startswith('.'):
        return '(%s %s %s)' % (render(m.group(1), defs, depth + 1, seen + (text,)), m.group(2),
                               render(m.group(3), defs, depth + 1, seen + (text,)))
    return body


def main():
    lines = function_lines()
    defs, debugs, sqrfs = collect(lines)
    only_sqrf = '--sqrf' in sys.argv
    if not only_sqrf:
        print('=' * 100)
        print('resolved intermediates')
        print('=' * 100)
        for name in sorted(debugs, key=str.lower):
            for v in dict.fromkeys(debugs[name]):
                if not re.match(r'^(\w+_[\d.]+|_\d+|vect_[\w.]+|vectp\.[\w.]+|\w+\.\d+_\d+)$', v):
                    continue
                print('%-26s %s' % (name, render(v, defs)))
    print()
    print('=' * 100)
    print('sqrf arguments (the seven-tap high passes)')
    print('=' * 100)
    for name, arg in sqrfs:
        print('%-26s %s' % (name, render(arg, defs)))


main()
