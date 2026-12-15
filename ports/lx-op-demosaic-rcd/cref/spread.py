"""How far apart the two builds of the *same* C source are, and where the port sits between them.

`harness_ship.exe` uses the flags `spikes/s4_dt_build/build/build.ninja` gives demosaic.c
(`-ffast-math`), which is what produced the captures. `harness_ieee.exe` uses `-fno-fast-math`,
so the source's expressions are evaluated in the source's order and the build is reproducible.
The distance between the two is the floor on any port's residual against the capture: it is the
reference compiler disagreeing with itself.

    ./cref/build.sh                       # needs MSYS2 UCRT64 gcc
    cargo build --release --example dump
    python cref/spread.py
"""

import json
import os
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TMP = os.path.join(D, 'spread_tmp.f32')


def lanes_diff(a, b):
    """Lane-by-lane differences between two equal-length `f32` blobs."""
    n = min(len(a), len(b)) // 4
    return sum(1 for i in range(n) if a[i * 4:i * 4 + 4] != b[i * 4:i * 4 + 4])


def run(cmd):
    subprocess.run(cmd, check=True, capture_output=True)
    blob = open(TMP, 'rb').read()
    os.unlink(TMP)
    return blob


def main():
    print('%-54s %9s %11s %11s %11s' % (
        'fixture', 'lanes', 'Rust/IEEE', 'ship/IEEE', 'Rust/ship'))
    tot = [0, 0, 0]
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        w, h = rec['buffer_wh']
        meth = str(rec['method'])
        args = [p + '.in.f32', str(w), str(h), rec['filters'], repr(rec['scaler']), TMP, meth]
        ship = run([os.path.join(D, 'harness_ship.exe')] + args)
        ieee = run([os.path.join(D, 'harness_ieee.exe')] + args)
        rust = run([os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')] + args)
        n = rec['lanes']
        a = lanes_diff(rust, ieee)
        b = lanes_diff(ship, ieee)
        c = lanes_diff(rust, ship)
        tot[0] += a
        tot[1] += b
        tot[2] += c
        print('%-54s %9d %11d %11d %11d' % (name[:54], n, a, b, c))
    print('%-54s %9s %11d %11d %11d' % ('TOTAL', '', tot[0], tot[1], tot[2]))
    print()
    print('Rust/IEEE is the port against a reproducible build of the reference source: zero means')
    print('bit-identical. ship/IEEE is the shipped compiler flags against that same source, which')
    print('is the irreducible part of the residual against the capture.')


main()
