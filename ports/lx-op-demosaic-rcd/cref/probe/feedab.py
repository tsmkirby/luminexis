"""Score candidate groupings of the statements that feed every later stage.

The capture gate's residual is spread evenly over every writer - green at a red site, the
opposite colour at a red site, red and blue at a green site - and sits deep inside RCD's written
interior. That shape means one shared input is wrong, not one writer: `VH_Dir` (step 1.2) is read
by step 3 and by step 4.3, and `PQ_Dir` (step 4.1) by step 4.2, so a rounding difference in either
moves about a quarter of all reconstructed pixels.

Each candidate below is a grouping `cref/probe/forest.py` shows somewhere in the dump; this
measures which one the shipped build actually implements, by counting differing lanes.

    python cref/probe/feedab.py
"""

import os
import re
import shutil
import subprocess

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = CRATE + r'\src\rcd.rs'
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

VH_CURRENT = """            let v_stat =
                EPSSQ.max(buffer_v[v2][col - 4] + (buffer_v[v1][col - 4] + buffer_v[v0][col - 4]));
            let h_stat = EPSSQ.max(buffer_h[col - 2] + (buffer_h[col - 3] + buffer_h[col - 4]));"""

CANDIDATES = [
    ('vh stat: V left-assoc, H right (source)',
     """            let v_stat =
                EPSSQ.max((buffer_v[v0][col - 4] + buffer_v[v1][col - 4]) + buffer_v[v2][col - 4]);
            let h_stat = EPSSQ.max((buffer_h[col - 4] + buffer_h[col - 3]) + buffer_h[col - 2]);"""),
    ('vh stat: V right, H left',
     """            let v_stat =
                EPSSQ.max(buffer_v[v2][col - 4] + (buffer_v[v1][col - 4] + buffer_v[v0][col - 4]));
            let h_stat = EPSSQ.max((buffer_h[col - 4] + buffer_h[col - 3]) + buffer_h[col - 2]);"""),
    ('vh stat: V left, H right',
     """            let v_stat =
                EPSSQ.max((buffer_v[v0][col - 4] + buffer_v[v1][col - 4]) + buffer_v[v2][col - 4]);
            let h_stat = EPSSQ.max(buffer_h[col - 2] + (buffer_h[col - 3] + buffer_h[col - 4]));"""),
]


def score():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def main():
    original = open(SRC).read()
    assert VH_CURRENT in original, 'vh pattern absent'
    base = score()
    print('baseline %d' % base)
    backup = SRC + '.feed'
    shutil.copyfile(SRC, backup)
    try:
        for label, new in CANDIDATES:
            open(SRC, 'w').write(original.replace(VH_CURRENT, new, 1))
            got = score()
            if got is None:
                print('%-44s build failed' % label)
                continue
            print('%-44s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)


main()
