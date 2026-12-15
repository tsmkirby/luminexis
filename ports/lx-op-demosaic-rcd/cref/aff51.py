"""Is the pooled ceiling the pool width, or the core mix? One benchmark per affinity mask.

On a hybrid CPU (i9-13900K: 8 P-cores with 16 threads, 16 E-cores) a pool of
`available_parallelism()` threads spans both kinds, and the slow ones set the critical path. This
runs the same workload pinned to one kind at a time by setting the process's affinity mask before
the pool is built, so the ceiling can be attributed.

    python cref/aff51.py

The masks are the machine's own: `0x0000FFFF` is the first 16 logical processors, which Windows
orders as the P-core's two threads first on this part; `0xFFFF0000` is the rest.
"""

import os
import re
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
EXE = os.path.join(CRATE, 'target', 'release', 'examples', 'poolbench.exe')

# Python's `int` affinity mask is a bitmask of logical processors, so the same values work.
CASES = [
    ('all cores', 0, None),
    ('P threads only (0-15)', 0x0000FFFF, None),
    ('E cores only (16-31)', 0xFFFF0000, None),
    ('one P thread', 0x00000001, None),
    ('8 threads on 16 P cpus', 0x0000FFFF, '8'),
    ('8 threads on 16 E cpus', 0xFFFF0000, '8'),
]

SCRIPT = r'''
import os, re, subprocess, sys
exe = sys.argv[1]
mask = int(sys.argv[2])
threads = sys.argv[3]
env = dict(os.environ)
if threads:
    env['LX_THREADS'] = threads
p = subprocess.Popen([exe], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env)
# Set the mask on the child as soon as it exists; the pool is built on the first parallel call,
# which happens well after process start.
try:
    import psutil
    psutil.Process(p.pid).cpu_affinity([i for i in range(32) if mask >> i & 1])
except ImportError:
    pass
out, _ = p.communicate()
print(out)
'''


def main():
    try:
        import psutil  # noqa: F401
    except ImportError:
        print('psutil is not installed; pip install psutil for the affinity cases')
        return
    for label, mask, threads in CASES:
        if not threads:
            threads = '0'
        p = subprocess.run([sys.executable, '-c', SCRIPT, EXE, str(mask), threads],
                           capture_output=True, text=True)
        line = ''
        for l in p.stdout.splitlines():
            if 'RCD total' in l:
                line = l.strip()
        print('%-26s mask %08x  threads %-3s  %s' % (label, mask, threads, line or p.stdout.strip()[-120:]),
              flush=True)


main()
