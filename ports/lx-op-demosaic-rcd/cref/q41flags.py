"""Which flag, exactly, makes the source's step 4.1 reproduce the shipped `PQ_Dir`?

`cref/probe/q41.c` is the source's own step 4.1; `cref/probe/q41perm.c` enumerates every
permutation and association of its three-term sums at `-O2`, where nothing is reassociated.

Run over fresh traces in directories of their own (an earlier manual run reused `cref/vhtrace`,
which other probes also write, and produced a stale answer), this says which `-ffast-math` member
carries the difference - reassociation, SLP vectorisation, the reciprocal form, or the signed-zero
assumption. That is what decides whether the tree is transcribable.

    python cref/q41flags.py [fixture]
"""

import json
import os
import re
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
SRC = os.path.join(D, 'probe', 'q41.c')
OUT = os.path.join(D, 'q41flags')

VARIANTS = [
    ('build.ninja flags', ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
                           '-fexpensive-optimizations', '-std=c99']),
    ('no reciprocal-math', ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
                            '-fexpensive-optimizations', '-fno-reciprocal-math', '-std=c99']),
    ('no associative-math', ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
                             '-fexpensive-optimizations', '-fno-associative-math', '-std=c99']),
    ('no signed-zeros', ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
                         '-fexpensive-optimizations', '-fno-signed-zeros', '-std=c99']),
    ('no tree-slp-vectorize', ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
                               '-fexpensive-optimizations', '-fno-tree-slp-vectorize', '-std=c99']),
    ('plain -O2 (source order)', ['-O2', '-std=c99']),
]


def main():
    os.environ['PATH'] = r'C:\msys64\ucrt64\bin;' + os.environ.get('PATH', '')
    name = sys.argv[1] if len(sys.argv) > 1 else 'canon_r6__corpus-canon-r6'
    p = os.path.join(FIX, name)
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt

    # A trace directory of our own, so no other probe can have left a plane in it.
    if os.path.isdir(OUT):
        for f in os.listdir(OUT):
            os.unlink(os.path.join(OUT, f))
    os.makedirs(OUT, exist_ok=True)
    r = subprocess.run([os.path.join(D, 'trace_ship.exe'), p + '.in.f32', str(bw), str(bh),
                        hex(filt), repr(scaler), OUT, '0', '0'], capture_output=True)
    if r.returncode:
        raise SystemExit('trace failed: %s' % r.stderr.decode()[:200])

    print('%s, tile (0,0), fresh trace' % name)
    for label, flags in VARIANTS:
        exe = os.path.join(OUT, 'q41_%s.exe' % re.sub(r'\W+', '_', label))
        b = subprocess.run([GCC] + flags + ['-o', exe, SRC], capture_output=True, text=True)
        if b.returncode:
            print('  %-28s build failed' % label)
            continue
        r = subprocess.run([exe, OUT, hex(filt), '112', '112'], capture_output=True, text=True)
        print('  %-28s %s' % (label, r.stdout.strip() or r.stderr.strip()[:60]))


main()
