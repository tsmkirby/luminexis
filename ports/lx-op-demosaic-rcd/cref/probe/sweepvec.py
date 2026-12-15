"""Census of the SLP-vectorised statements in the shipped `rcd_demosaic` GIMPLE.

Prints, per basic block, every statement of the dump that mentions a vector type, `VEC_PERM` or
`.REDUC_PLUS`. Those are the statements where gcc's `-ffast-math` lowering can be lane-indexed:
the vector body and the scalar tail of the same source statement can carry different trees, and a
single expression cannot then reproduce the shipped behaviour.

    python cref/probe/sweepvec.py            # every vector statement, raw GIMPLE
    python cref/probe/sweepvec.py --count    # just the per-block counts
"""

import os
import re
import sys

DUMP = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'tu.optimized')
FN = 'rcd_demosaic._omp_fn.0'
BB_RE = re.compile(r'^  <bb (\d+)>')
DEBUG_RE = re.compile(r'^# DEBUG (\w+) => (.+)$')


def main():
    lines = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
    start = next(i for i, l in enumerate(lines)
                 if l.startswith(';; Function ') and '(%s,' % FN in l)
    end = next((j for j in range(start + 1, len(lines))
                if lines[j].startswith(';; Function ')), len(lines))
    bb = None
    hits = {}
    names = {}
    for l in lines[start + 1:end]:
        m = BB_RE.match(l)
        if m:
            bb = int(m.group(1))
            continue
        if bb is None:
            continue
        s = l.strip()
        dm = DEBUG_RE.match(s)
        if dm:
            names.setdefault(bb, []).append(dm.group(1))
            continue
        if 'vector(' not in s and 'VEC_PERM' not in s and '.REDUC_PLUS' not in s:
            continue
        hits.setdefault(bb, []).append(s)
    count = '--count' in sys.argv
    for b, stmts in hits.items():
        print('===== <bb %d>  %s' % (b, ' '.join(dict.fromkeys(names.get(b, [])))))
        if count:
            print('   %d vector statements' % len(stmts))
            continue
        for s in stmts:
            print('  ' + s)


main()
