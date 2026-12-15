"""How close one reference build is to the capture, per fixture.

Unlike `table.py` this takes the executable on the command line, so candidate builds can be
compared without editing anything:

    python cref/versus.py harness_ship.exe [fixture-substring ...]
"""

import json
import os
import struct
import subprocess
import sys

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ieee.json')))
TMP = os.path.join(D, 'versus_tmp.f32')


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def main():
    exe = sys.argv[1]
    if not os.path.isabs(exe):
        exe = os.path.join(D, exe)
    picks = sys.argv[2:]
    total = lanes_total = 0
    print('%-50s %8s %9s %8s' % ('fixture', 'differ', 'maxulp', 'lanes'))
    for name in sorted(TABLE):
        if picks and not any(p in name for p in picks):
            continue
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
        subprocess.run([exe] + args, check=True, capture_output=True)
        got = f32s(TMP)
        os.unlink(TMP)
        want = f32s(p + '.out.f32')
        lanes = min(rec['lanes'], len(want))
        windowed = [ow, oh] != [bw, bh]
        d = mx = 0
        for k in range(lanes):
            if windowed:
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin) * bw + pxx + margin) * 4 + lane
            else:
                g = k
            if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
                continue
            d += 1
            mx = max(mx, ulp(want[k], got[g]))
        total += d
        lanes_total += lanes
        print('%-50s %8d %9d %8d' % (name[:50], d, mx, lanes))
    print('%-50s %8d %9d %8d' % ('TOTAL', total, 0, lanes_total))


main()
