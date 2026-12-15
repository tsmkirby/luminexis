"""Does the port differ from the capture on the same lanes the shipped build does?

If the port's residual against the capture is the reference compiler's reassociation rather than a
defect, the two difference sets should largely coincide.

    ./cref/build.sh && cargo build --release --example dump && python cref/overlap.py
"""

import json
import os
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TMP = os.path.join(D, 'overlap_tmp.f32')


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def bits(x):
    return struct.pack('<f', x)


def main():
    print('%-48s %9s %8s %9s %9s %9s' % (
        'fixture', 'lanes', 'port!=cap', 'ship!=cap', 'both', 'port only'))
    tot = [0, 0, 0, 0]
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        windowed = [ow, oh] != [bw, bh]
        args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
        subprocess.run([os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')] + args, check=True, capture_output=True)
        port = f32s(TMP)
        subprocess.run([os.path.join(D, 'harness_ship.exe')] + args, check=True, capture_output=True)
        ship = f32s(TMP)
        os.unlink(TMP)
        want = f32s(p + '.out.f32')
        n = min(rec['lanes'], len(want))
        a = b = both = 0
        for k in range(n):
            if windowed:
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin) * bw + pxx + margin) * 4 + lane
            else:
                g = k
            pa = bits(port[g]) != bits(want[k])
            sa = bits(ship[g]) != bits(want[k])
            a += pa
            b += sa
            both += pa and sa
        tot[0] += a
        tot[1] += b
        tot[2] += both
        tot[3] += a - both
        print('%-48s %9d %8d %9d %9d %9d' % (name[:48], n, a, b, both, a - both))
    print('%-48s %9s %8d %9d %9d %9d' % ('TOTAL', '', *tot))
    print()
    print('"both" is where the port and the shipped build disagree with the capture together;')
    print('"port only" is where the port does and the shipped build does not.')


main()
