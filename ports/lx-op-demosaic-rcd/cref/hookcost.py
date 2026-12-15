"""Do the stage-trace hooks cost pooled time? A/B the port with them removed.

The hooks are a generic `Sink` whose processing-path impl is empty, so they should monomorphise
away. This checks it by measuring the same crate twice: as written, and with the hook statements
deleted from `run_tile`. Everything else is identical.

    python cref/hookcost.py [runs]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

HOOK = re.compile(r'^    trace\.(?:cfa|vh|lpf|g|pq0|pq1|rb|rgb)\(.*\);\n', re.M)


def bench(label):
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    got = []
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'LX_THREADS=0\s+RCD.*p50 ([\d.]+) ms', line)
        if m:
            got.append(float(m.group(1)))
    print('  %-18s %s' % (label, '  '.join('%.1f ms' % v for v in got)), flush=True)


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    original = open(SRC, encoding='utf-8').read()
    stripped, n = HOOK.subn('', original)
    print('  removed %d hook statements for the second half' % n)
    backup = SRC + '.hookcost'
    shutil.copyfile(SRC, backup)
    try:
        for i in range(runs):
            bench('with hooks (%d)' % i)
        open(SRC, 'w', encoding='utf-8').write(stripped)
        for i in range(runs):
            bench('without (%d)' % i)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
