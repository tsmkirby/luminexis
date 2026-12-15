"""Load-balance experiment: one band per worker task instead of contiguous chunks.

`rcd_demosaic` splits the 44 vertical bands into `div_ceil(workers)` contiguous chunks. This
patches the split policy so the alternatives can be timed; every variant is a *scheduling* change
and is expected to be bit-identical (bands write disjoint rows).

    python cref/sched51.py [variant ...]
"""

import io
import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RCD = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\\.cargo\\bin\\cargo.exe')

OLD = '    let per = num_vertical.div_ceil(workers);'

VARIANTS = {
    'chunked': OLD,
    'per-band': '    let per = 1usize;',
    'per-2': '    let per = 2usize;',
    'per-3': '    let per = 3usize;',
}


def bench():
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    out = {}
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'(LX_THREADS=\d)\s+RCD.*p50 ([\d.]+) ms', line)
        if m:
            out[m.group(1)] = float(m.group(2))
    if not out:
        raise SystemExit((p.stdout + p.stderr)[-3000:])
    return out


def main():
    picks = sys.argv[1:] or list(VARIANTS)
    original = io.open(RCD, encoding='utf-8').read()
    if OLD not in original:
        raise SystemExit('split policy has changed; update cref/sched51.py')
    backup = RCD + '.sched51'
    shutil.copyfile(RCD, backup)
    try:
        for name in picks:
            io.open(RCD, 'w', encoding='utf-8').write(original.replace(OLD, VARIANTS[name], 1))
            got = bench()
            print('%-10s %s' % (name, '  '.join('%s %6.1f ms' % (k, v) for k, v in sorted(got.items()))),
                  flush=True)
    finally:
        shutil.copyfile(backup, RCD)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
