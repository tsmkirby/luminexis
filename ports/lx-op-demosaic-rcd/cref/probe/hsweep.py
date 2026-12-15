"""Score the horizontal pass's remaining degrees of freedom: lane phase and lane order.

`cref/probe/vhwhere.py` shows the port's `VH_Dir` differs from the shipped build's on 2.9 % of
interior lanes, spread evenly over `(col-4)&3` and over rows - so the four SLP trees are assigned
to the right classes and something finer is off. The GIMPLE does not pin it down: `ivtmp.5927`
enters the vectorised loop at 7 while the store is `&bufferH - 28B`, and the loads are hoisted
across the loop's rotation, so which tree a given column gets is a question to be scored.

    python cref/probe/hsweep.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CALL = 'hp7_h_lane(off & 3,'
BODY_FN = """    if tile_cols > 10 {
        4 * ((tile_cols - 11) / 4 + 1)
    } else {
        0
    }"""


def gate():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def perm_call(phase, perm):
    idx = '(off + %d) & 3' % phase if phase else '(off & 3)'
    if perm is None:
        return 'hp7_h_lane(%s,' % idx
    return 'hp7_h_lane([%s][%s],' % (','.join(str(v) for v in perm), idx)


def main():
    original = open(SRC, encoding='utf-8').read()
    if CALL not in original:
        raise SystemExit('lane call absent - the port changed shape')
    backup = SRC + '.hsweep'
    shutil.copyfile(SRC, backup)
    results = []
    try:
        base = gate()
        print('baseline %d' % base, flush=True)
        results.append((base, 'phase 0, dump order (control)'))
        for phase in range(4):
            for perm in (None, (1, 0, 3, 2), (3, 2, 1, 0), (1, 2, 3, 0), (3, 0, 1, 2)):
                if phase == 0 and perm is None:
                    continue
                new = original.replace(CALL, perm_call(phase, perm), 1)
                open(SRC, 'w', encoding='utf-8').write(new)
                got = gate()
                open(SRC, 'w', encoding='utf-8').write(original)
                label = 'phase %d, %s' % (phase, 'dump order' if perm is None else str(perm))
                if got is None:
                    print('%-34s build failed' % label, flush=True)
                    continue
                results.append((got, label))
                print('%-34s %8d  (%+d)' % (label, got, got - base), flush=True)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
    results.sort()
    print()
    for got, label in results[:5]:
        print('%8d  %s' % (got, label))


main()
