"""Residual distribution of the port against the capture, bucketed by ULP distance.

    cargo build --release --example dump
    python cref/residuals.py

For a window capture the stored output is the window at four lanes, taken from the buffer the
harness ran over; the index of each stored lane in that buffer is recomputed here.
"""

import json
import os
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RUST = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
BUCKETS = [0, 1, 2, 4, 8, 16, 64, 1024, 10 ** 9]


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def main():
    print('%-56s %9s %8s  %s' % ('fixture', 'lanes', 'differ', 'ULP histogram: <=0 <=1 <=2 <=4 <=8 <=16 <=64 <=1024 more'))
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        want = f32s(p + '.out.f32')
        tmp = os.path.join(CRATE, 'cref', 'res_tmp.f32')
        subprocess.run(
            [RUST, p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), tmp, str(rec['method'])],
            check=True, capture_output=True,
        )
        got = f32s(tmp)
        os.unlink(tmp)
        windowed = [ow, oh] != [bw, bh]
        hist = [0] * len(BUCKETS)
        nd = 0
        n = min(rec['lanes'], len(want))
        for k in range(n):
            g = k
            if windowed:
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin) * bw + pxx + margin) * 4 + lane
            if struct.pack('<f', want[k]) != struct.pack('<f', got[g]):
                nd += 1
                u = ulp(want[k], got[g])
                for i, b in enumerate(BUCKETS):
                    if u <= b:
                        hist[i] += 1
                        break
        print('%-56s %9d %8d  %s' % (name[:56], n, nd, ' '.join('%d' % x for x in hist)))


main()
