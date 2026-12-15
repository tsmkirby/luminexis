"""A coarse map of where a reference build differs from the capture.

Prints, for one fixture, the mismatching lane count per 16x16 block of the output window, so a
structured residual (a band, a border, a tile) is visible instead of a single total.

    python cref/map.py <fixture> [exe] [lanes|pixels]
"""

import json
import os
import struct
import subprocess
import sys

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TMP = os.path.join(D, 'map_tmp.f32')
BLOCK = 32


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    name = sys.argv[1]
    exe = sys.argv[2] if len(sys.argv) > 2 else 'harness_ship.exe'
    if not os.path.isabs(exe):
        cand = os.path.join(D, exe)
        exe = cand if os.path.exists(cand) else os.path.join(CRATE, 'target', 'release', 'examples', exe)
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
    bad = set()
    for k in range(lanes):
        if windowed:
            px, lane = divmod(k, 4)
            py, pxx = divmod(px, ow)
            g = ((py + margin) * bw + pxx + margin) * 4 + lane
        else:
            g = k
            py, pxx = divmod(k, bw)
        if struct.pack('<f', want[k]) != struct.pack('<f', got[g]):
            bad.add((py, pxx) if windowed else (py, pxx))
    w, h = (ow, oh) if windowed else (bw, bh)
    print('%s: %d differing pixels over %dx%d' % (name, len(bad), w, h))
    by_row = {}
    by_col = {}
    for (y, x) in bad:
        by_row[y] = by_row.get(y, 0) + 1
        by_col[x] = by_col.get(x, 0) + 1
    rows = sorted(by_row.items(), key=lambda kv: -kv[1])[:8]
    cols = sorted(by_col.items(), key=lambda kv: -kv[1])[:8]
    print('  worst rows:', ', '.join('%d:%d' % kv for kv in rows))
    print('  worst cols:', ', '.join('%d:%d' % kv for kv in cols))
    print('  rows touched: %d of %d, cols touched: %d of %d'
          % (len(by_row), h, len(by_col), w))
    print('     ' + ''.join('%4d' % (x // BLOCK) for x in range(0, w, BLOCK)))
    for y0 in range(0, h, BLOCK):
        line = ''
        for x0 in range(0, w, BLOCK):
            n = sum(1 for (y, x) in bad if y0 <= y < y0 + BLOCK and x0 <= x < x0 + BLOCK)
            line += '%4s' % (n if n else '.')
        print('%4d %s' % (y0 // BLOCK, line))


main()
