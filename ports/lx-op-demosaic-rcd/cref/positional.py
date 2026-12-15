"""Positional structure of a build's residual against the capture.

The shipped `rcd_demosaic` vectorises steps 1.2 and 4.1 four columns at a time: the packed
body computes each discriminator with `rcpps` plus one Newton-Raphson step, and the scalar
tail of the same loop uses an exact `divss`. If that is what separates a build from the
capture, the differing lanes are not spread evenly over the columns - they land where the
vector body covers them, and not where the tail does.

    python cref/positional.py <exe> <fixture> [--mod 4]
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
TMP = os.path.join(D, 'pos_tmp.f32')


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    exe = sys.argv[1]
    if not os.path.isabs(exe):
        cand = os.path.join(D, exe)
        exe = cand if os.path.exists(cand) else os.path.join(CRATE, 'target', 'release', 'examples', exe)
    name = sys.argv[2]
    mod = int(sys.argv[3]) if len(sys.argv) > 3 else 4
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
    by_col = {}
    by_row = {}
    tot_col = {}
    tot_row = {}
    n = 0
    for k in range(lanes):
        if windowed:
            px, lane = divmod(k, 4)
            py, pxx = divmod(px, ow)
            g = ((py + margin) * bw + pxx + margin) * 4 + lane
            row, col = py + margin, pxx + margin
        else:
            g = k
            row, col = divmod(k, bw)
        tot_col[col % mod] = tot_col.get(col % mod, 0) + 1
        tot_row[row % mod] = tot_row.get(row % mod, 0) + 1
        if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
            continue
        n += 1
        by_col[col % mod] = by_col.get(col % mod, 0) + 1
        by_row[row % mod] = by_row.get(row % mod, 0) + 1
    print('%s: %d differing lanes' % (name, n))
    print('  col mod %d  differ / total  (rate)' % mod)
    for m in range(mod):
        c, t = by_col.get(m, 0), tot_col.get(m, 0)
        print('    %d  %8d / %8d  %.3f%%' % (m, c, t, 100.0 * c / max(t, 1)))
    print('  row mod %d  differ / total  (rate)' % mod)
    for m in range(mod):
        c, t = by_row.get(m, 0), tot_row.get(m, 0)
        print('    %d  %8d / %8d  %.3f%%' % (m, c, t, 100.0 * c / max(t, 1)))


main()
