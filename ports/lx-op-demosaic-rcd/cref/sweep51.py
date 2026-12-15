"""The makespan curve: pooled tiles time against worker count, optionally pinned to core sets.

P4-51's ceiling question is not "how fast is the kernel per core" but "how well does the pool fill
the machine". `LX_THREADS=N` sets the width; this sweeps it, so the granularity loss (44 bands over
N workers) and the core mix can be read off separately.

    python cref/sweep51.py [seconds-of-patience]

Each row is one process invocation of `examples/poolbench`, which reports the tile loop on its own.
"""

import os
import re
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
EXE = os.path.join(CRATE, 'target', 'release', 'examples', 'poolbench.exe')

WIDTHS = [1, 4, 8, 11, 12, 16, 22, 24, 28, 32, 44, 48]

# Windows logical-processor order on a 13900K puts each P-core's two threads first.
MASKS = {
    'all': 0,
    'P only': 0x0000FFFF,
    'E only': 0xFFFF0000,
}

RUNNER = r'''
import os, subprocess, sys
exe, mask, threads = sys.argv[1], int(sys.argv[2]), sys.argv[3]
env = dict(os.environ)
if threads != '-':
    env['LX_THREADS'] = threads
p = subprocess.Popen([exe], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, text=True, env=env)
if mask:
    import psutil
    psutil.Process(p.pid).cpu_affinity([i for i in range(32) if mask >> i & 1])
p.wait()
'''


def run(mask, threads):
    env = dict(os.environ)
    env['LX_THREADS'] = str(threads)
    p = subprocess.run([EXE], capture_output=True, text=True, env=env)
    for line in p.stdout.splitlines():
        m = re.search(r'tiles\s+([\d.]+) ms', line)
        if m:
            return float(m.group(1))
    return None


def main():
    print('%6s %8s %8s %8s' % ('threads', 'all', 'P only', 'E only'))
    # Affinity needs the mask set on a child process, so those cases go through psutil.
    import psutil  # noqa: F401
    for n in WIDTHS:
        cells = []
        for label in ('all', 'P only', 'E only'):
            mask = MASKS[label]
            if not mask:
                v = run(mask, n)
            else:
                env = dict(os.environ, LX_THREADS=str(n))
                p = subprocess.Popen([EXE], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=env)
                psutil.Process(p.pid).cpu_affinity([i for i in range(32) if mask >> i & 1])
                out, _ = p.communicate()
                v = None
                for line in out.splitlines():
                    m = re.search(r'tiles\s+([\d.]+) ms', line)
                    if m:
                        v = float(m.group(1))
            cells.append('%8.1f' % v if v else '%8s' % '-')
        print('%6d %s' % (n, ' '.join(cells)), flush=True)


main()
