"""Build the stage-trace harness: the shipped sources with `rcd.c` swapped for a traced copy.

`cref/harness_trace.c` includes darktable's own `basics.c`, `passthrough.c` and `ppg.c` and a
copy of `rcd.c` that `cref/tracepatch.py` has instrumented to dump each intermediate tile plane.
Compiled with `build.ninja`'s flags this is the shipped lowering, so the dumped planes are the
oracle for `examples/trace.rs` in the port.

    python cref/build_trace.py
"""

import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
FLAGS = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
         '-fexpensive-optimizations', '-std=c99']


def main():
    subprocess.run([sys.executable, os.path.join(D, 'tracepatch.py'),
                    SRC + '/rcd.c', os.path.join(D, 'probe', 'rcd_trace.c')], check=True)
    exe = os.path.join(D, 'trace_ship.exe')
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    cmd = ' '.join([GCC] + FLAGS + ['-I' + SRC, '-I' + D, '-I' + os.path.join(D, 'probe'),
                                    os.path.join(D, 'harness_trace.c'), '-o', exe, '-lm'])
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode:
        print(p.stdout[-3000:])
        print(p.stderr[-3000:])
        raise SystemExit('build failed')
    print('built', exe)


main()
