"""Search the lane-to-tree assignment of `rcd.c:205`'s SLP body against the shipped oracle.

`cref/probe/lanephase.py` fixed the *phase* (which column the loop's first lane computes) and the
body length by score, and both were already right. What it did not test is the *order* of the four
body trees: `_949`, `_2411`, `_2359`, `_1933` land in `bufferH[0..3]` of the first vector, but the
loads are hoisted across the loop's rotation, so which tree a given column gets is a permutation
that has to be measured, not read.

This scores all 24 permutations over the nine windowed captures (the ones the gate is about, and
fast to run), keeps the best, and prints the whole table so the choice is on the record.

    python cref/probe/laneperm.py
"""

import itertools
import os
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

# The four arms of `hp7_h_lane`, in the order the code writes them: 0 = `_949`, 1 = `_2411`,
# 2 = `_2359`, 3 = `_1933`.
NAMES = {0: '_949', 1: '_2411', 2: '_2359', 3: '_1933'}
OLD = 'hp7_h_lane(off & 3,'
NEW = 'hp7_h_lane(perm(off & 3),'


PERM_FN = """
/// The lane-to-tree permutation under test, written by `cref/probe/laneperm.py`.
#[inline]
fn perm(lane: usize) -> usize {
    %s
}
"""


def build_and_score(perm):
    """Write the permutation in, build, and score the nine windowed captures."""
    table = ', '.join(str(v) for v in perm)
    body = PERM_FN % 'match lane { %s }' % ' '.join(
        '%d => %d,' % (i, perm[i]) for i in range(4))
    src = open(SRC + '.orig').read()
    src = src.replace(OLD, NEW, 1)
    # put the helper just before `hp7_h`'s own doc comment
    anchor = '/// `rcd.c:205` at one column, then `sqrf`'
    src = src.replace(anchor, body.strip('\n') + '\n\n' + anchor, 1)
    open(SRC, 'w').write(src)
    p = subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                       cwd=CRATE, capture_output=True)
    if p.returncode:
        return None
    dump = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
    r = subprocess.run([sys.executable, os.path.join(CRATE, 'cref', 'score.py'), dump, '--frame',
                        'canon', 'leica', 'nikon'],
                       cwd=CRATE, capture_output=True, text=True)
    for line in r.stdout.splitlines():
        if line.startswith('TOTAL'):
            return int(line.split()[1])
    return None


def main():
    shutil.copyfile(SRC, SRC + '.orig')
    results = []
    try:
        for perm in itertools.permutations(range(4)):
            got = build_and_score(perm)
            label = ' '.join(NAMES[v] for v in perm)
            print('%-34s %s' % (label, got), flush=True)
            if got is not None:
                results.append((got, perm))
    finally:
        shutil.copyfile(SRC + '.orig', SRC)
        os.unlink(SRC + '.orig')
        subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                       cwd=CRATE, capture_output=True)
    results.sort()
    print()
    for got, perm in results[:5]:
        print('%8d  %s' % (got, ' '.join(NAMES[v] for v in perm)))


main()
