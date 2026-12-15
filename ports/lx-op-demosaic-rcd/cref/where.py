"""Where the residual against the capture actually sits.

For one fixture, run a reference build (default `harness_ship.exe`) and the port, and report the
global coordinates of every lane that differs from the capture, bucketed by RCD tile role:

  interior   tile with 10-pixel borders on every side, the RCD interior proper;
  margin     tile that touches the image edge, where the source writes from RCD_MARGIN;
  partial    a tile that is clipped by the right or bottom edge, where the source reads
             scratch it never filled;
  ppg        a row or column PPG owns (outside every tile's written range).

    python cref/where.py canon_r6__corpus-canon-r6 [exe]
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
TMP = os.path.join(D, 'where_tmp.f32')

TILE = 112
BORDER = 10
MARGIN = 9
VALID = TILE - 2 * BORDER


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def run(exe, args):
    subprocess.run([exe] + args, check=True, capture_output=True)
    out = f32s(TMP)
    os.unlink(TMP)
    return out


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def classify(row, col, bw, bh):
    nv = 1 + (bh - 2 * BORDER - 1) // VALID
    nh = 1 + (bw - 2 * BORDER - 1) // VALID
    tv = min(row // VALID, nv - 1)
    th = min(col // VALID, nh - 1)
    rs, cs = tv * VALID, th * VALID
    re = min(rs + TILE, bh)
    ce = min(cs + TILE, bw)
    first_v = rs + (MARGIN if tv == 0 else BORDER)
    last_v = re - (MARGIN if tv + 1 == nv else BORDER)
    first_h = cs + (MARGIN if th == 0 else BORDER)
    last_h = ce - (MARGIN if th + 1 == nh else BORDER)
    if not (first_v <= row < last_v and first_h <= col < last_h):
        return 'ppg'
    if rs + TILE > bh or cs + TILE > bw:
        return 'partial'
    return 'interior'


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
    got = run(exe, args)
    port = run(os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe'), args)
    want = f32s(p + '.out.f32')
    lanes = min(rec['lanes'], len(want))
    windowed = [ow, oh] != [bw, bh]
    for label, buf in (('ref', got), ('port', port)):
        buckets = {}
        worst = 0
        examples = []
        for k in range(lanes):
            if windowed:
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin) * bw + pxx + margin) * 4 + lane
                row, col = py + margin, pxx + margin
            else:
                g = k
                row, col = divmod(k, bw)
                lane = 0
            if struct.pack('<f', want[k]) == struct.pack('<f', buf[g]):
                continue
            b = classify(row, col, bw, bh)
            buckets[b] = buckets.get(b, 0) + 1
            u = ulp(want[k], buf[g])
            worst = max(worst, u)
            if len(examples) < 12:
                examples.append((row, col, lane, b, u, want[k], buf[g]))
        print('%s: %d differing lanes, max %d ulp' % (label, sum(buckets.values()), worst))
        for k in sorted(buckets):
            print('   %-9s %d' % (k, buckets[k]))
        for e in examples:
            print('   row %5d col %5d lane %d %-9s %d ulp  want %.9g got %.9g' % e)


main()
