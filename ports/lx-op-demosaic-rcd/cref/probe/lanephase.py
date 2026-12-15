"""Measure the lane mapping and the body/tail split against the shipped oracle.

`cref/probe/hpmap.py` tried to read the per-column tree off a standalone build of `rcd.c:205` and
mostly printed `NONE`: the shipped build's software pipelining means a standalone copy of that
loop is not the shipped loop, so that measurement cannot answer the question. What can is the one
P4-43 prescribes - apply a candidate, score it with `cref/score.py`, keep it if the count falls.

This searches the two numbers the SSA leaves ambiguous and the trees do not:

- the **lane phase**: which of the four body trees the loop's first column gets. The vector store
  is `&bufferH + -28B + ivtmp.5927 * 4` with `ivtmp.5927` entering at 7, so `-28B` lands the
  vector on `bufferH[0]`, but the loads are hoisted across the loop's rotation, so the phase is
  measured rather than assumed;
- the **body length**: how many columns the SLP body covers before the peeled tail starts.

    python cref/probe/lanephase.py            # the search, with the current port as the base
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

LANE = 'hp7_h_lane(off & 3,'
BODY = """    if tile_cols > 10 {
        4 * ((tile_cols - 11) / 4 + 1)
    } else {
        0
    }"""


def score(exe='dump.exe'):
    """The capture gate's count, from `cref/score.py` at the frame phase."""
    dump = os.path.join(CRATE, 'target', 'release', 'examples', exe)
    p = subprocess.run([sys.executable, os.path.join(CRATE, 'cref', 'score.py'), dump, '--frame'],
                       cwd=CRATE, capture_output=True, text=True)
    for line in p.stdout.splitlines():
        if line.startswith('TOTAL'):
            return int(line.split()[1])
    return None


def gate():
    """The asserted gate's count: `oracle_pixels::reconstructed_lanes_match_the_capture`."""
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def build():
    subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'],
                   cwd=CRATE, capture_output=True)


def main():
    original = open(SRC).read()
    if LANE not in original:
        raise SystemExit('lane call absent - the port changed shape')
    backup = SRC + '.phase'
    shutil.copyfile(SRC, backup)
    try:
        build()
        base = score()
        print('baseline %d' % base)
        for phase in range(4):
            for tail in (-1, 0, 1):
                new = original.replace(LANE, 'hp7_h_lane((off + %d) & 3,' % phase, 1)
                body = BODY.replace('4 * ((tile_cols - 11) / 4 + 1)',
                                    '4 * ((tile_cols - 11) / 4 + 1) %s' % (
                                        '' if tail == 0 else
                                        ('- 4' if tail < 0 else '+ 4')))
                new = new.replace(BODY, body, 1)
                open(SRC, 'w').write(new)
                build()
                got = score()
                label = 'phase %d, body%+d' % (phase, 4 * tail)
                if got is None:
                    print('%-20s build failed' % label)
                    continue
                print('%-20s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)
        build()


main()
