"""Is part of the residual PPG pass 3's OpenMP race rather than `-ffast-math`?

`harness_omp.exe` maps `DT_OMP_FOR` onto real OpenMP, so PPG's passes run the way the capture's
build ran them; `harness_ship.exe` compiles the pragmas away and so is serial, like the port.
`harness_ieee.exe` is serial *and* free of fast-math, which is the port's own semantics.

Every column counts only the lanes the capture actually stored.

    ./cref/build.sh && python cref/omp.py
"""

import json
import os
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TMP = os.path.join(D, 'omp_tmp.f32')
EXES = ('harness_ship.exe', 'harness_omp.exe', 'harness_ieee.exe')


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    print('%-46s %9s %s' % ('fixture', 'lanes', '  '.join('%-11s' % e[8:-4] for e in EXES)))
    tot = {e: 0 for e in EXES}
    n_all = 0
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        windowed = [ow, oh] != [bw, bh]
        args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
        want = f32s(p + '.out.f32')
        n = min(rec['lanes'], len(want))
        n_all += n
        cells = []
        for e in EXES:
            subprocess.run([os.path.join(D, e)] + args, check=True, capture_output=True, env=env)
            got = f32s(TMP)
            d = 0
            for k in range(n):
                g = k
                if windowed:
                    px, lane = divmod(k, 4)
                    py, pxx = divmod(px, ow)
                    g = ((py + margin) * bw + pxx + margin) * 4 + lane
                if struct.pack('<f', want[k]) != struct.pack('<f', got[g]):
                    d += 1
            tot[e] += d
            cells.append('%d' % d)
        print('%-46s %9d %s' % (name[:46], n, '  '.join('%-11s' % c for c in cells)))
    print('%-46s %9d %s' % ('TOTAL', n_all, '  '.join('%-11d' % tot[e] for e in EXES)))
    print()
    print('Columns: ship = shipped flags, serial; omp = shipped flags, PPG passes on OpenMP;')
    print('ieee = no fast-math, serial (the port\'s semantics).')


main()
