"""Every association gcc emits for PPG's named intermediates, copy by copy.

PPG's passes 2 and 3 each contain a loop whose body gcc duplicated: pass 2 splits at its
`i == border` jump into a pre-jump and a post-jump copy, and pass 3 splits at its own `margin`
jump. Each copy is a separate SSA region, so gcc reassociates each one independently and a named
intermediate - `guessx`, `guessy`, `diffx`, `diffy`, `guess1`, `guess2`, `diff1`, `diff2` - can come
out with a different tree in each.

`cref/probe/forest.py` resolves `rcd_demosaic._omp_fn.0`; this walks `demosaic_ppg._omp_fn.0` and
`._omp_fn.1` and prints, for each `# DEBUG <name> => <ssa>`, the tree that ssa holds, with its leaves
named by the source expression gcc itself recorded (`D#NNNN => ...` chains). Distinct groupings then
appear as distinct lines, which is the list the port has to implement per copy.

    python cref/probe/ppgforest.py            # every named intermediate, both functions
    python cref/probe/ppgforest.py guessy     # one name
"""

import os
import re
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DUMP = os.path.join(CRATE, 'cref', 'probe', 'tu.optimized')
FNS = ('demosaic_ppg._omp_fn.0', 'demosaic_ppg._omp_fn.1')


def blocks(fn_name):
    lines = open(DUMP, encoding='utf-8', errors='replace').read().splitlines()
    start = next(i for i, l in enumerate(lines)
                 if l.startswith(';; Function ') and '(%s,' % fn_name in l)
    end = next((j for j in range(start + 1, len(lines)) if lines[j].startswith(';; Function ')),
               len(lines))
    body = lines[start + 1:end]
    order, cur = [], None
    stmts, debug = {}, {}
    for l in body:
        m = re.match(r'^  <bb (\d+)>', l)
        if m:
            cur = int(m.group(1))
            order.append(cur)
            stmts[cur] = []
            continue
        if cur is None:
            continue
        s = l.strip()
        if not s or s.startswith('#'):
            dm = re.match(r'^# DEBUG (\S+) => (.+)$', s)
            if dm:
                debug.setdefault(cur, []).append((dm.group(1), dm.group(2).strip()))
            continue
        stmts[cur].append(s)
    defs = {}
    for bb in order:
        for s in stmts[bb]:
            m = re.match(r'^([\w.$]+)\s*=\s*(.+);$', s)
            if m:
                defs[m.group(1)] = m.group(2).strip()
    return order, stmts, debug, defs


def expand(text, defs, depth=0, seen=None):
    """Substitute `#DEBUG D#n => ..` chains and one level of SSA arithmetic."""
    if depth > 12:
        return text
    seen = seen or set()
    out = text
    for name in sorted(set(re.findall(r'[A-Za-z_][\w.$]*', text)), key=len, reverse=True):
        if name in seen:
            continue
        body = defs.get(name)
        if body is None or len(body) > 220:
            continue
        # only substitute pure arithmetic over loads, so the tree stays readable
        if not re.match(r'^[\w.$ \t+\-*/()\[\]|]*$', body):
            continue
        out = re.sub(r'\b%s\b' % re.escape(name), '(%s)' % body, out)
        seen.add(name)
    return out


def main():
    want = sys.argv[1] if len(sys.argv) > 1 else None
    for fn in FNS:
        order, stmts, debug, defs = blocks(fn)
        print('===== %s =====' % fn)
        for bb in order:
            for name, ssa in debug.get(bb, []):
                if not re.match(r'^[a-z_]+(_\d+)?$', name) or name.startswith('D#'):
                    continue
                if name in ('row', 'col', 'filters', 'buf', 'k', 'i', 'j', 'm', 'M'):
                    continue
                if want and name != want:
                    continue
                body = defs.get(ssa)
                if body is None:
                    continue
                if not re.match(r'^[\w.$ \t+\-*/()\[\]|]*$', body):
                    continue
                tree = expand(body, defs)
                print('  bb %-4d %-10s %s' % (bb, name, re.sub(r'\s+', ' ', tree)[:190]))


main()
