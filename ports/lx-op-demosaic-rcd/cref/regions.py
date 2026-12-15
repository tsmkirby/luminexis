"""Classify a build's residual against the capture by RCD region, over every fixture.

For each differing lane, work out which part of `rcd_demosaic` produced the pixel:

  tile_int   inside an RCD tile's written range, tile interior (both axes)
  tile_marg  inside the written range, but the tile touches an image edge
  tile_part  inside the written range, on a tile clipped by the right/bottom edge
  ppg        outside every tile's written range, so PPG's result is the output

and, separately, how far the pixel is from the nearest tile seam.

    python cref/regions.py <exe> [fixture-substring]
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
TMP = os.path.join(D, 'regions_tmp.f32')

TILE = 112
BORDER = 10
MARGIN = 9
VALID = TILE - 2 * BORDER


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
        cand = os.path.join(D, exe)
        exe = cand if os.path.exists(cand) else os.path.join(CRATE, 'target', 'release', 'examples', exe)
    picks = sys.argv[2:]
    buckets = {}
    seam_hist = {}
    total = 0
    print('%-50s %8s %8s %8s %8s %8s %8s' % ('fixture', 'tile_int', 'tile_marg', 'tile_part', 'ppg', 'maxulp', 'lanes'))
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
        nv = 1 + (bh - 2 * BORDER - 1) // VALID
        nh = 1 + (bw - 2 * BORDER - 1) // VALID
        cnt = {'tile_int': 0, 'tile_marg': 0, 'tile_part': 0, 'ppg': 0}
        mx = 0
        for k in range(lanes):
            if windowed:
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin) * bw + pxx + margin) * 4 + lane
                row, col = py + margin, pxx + margin
            else:
                g = k
                row, col = divmod(k, bw)
            if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
                continue
            mx = max(mx, ulp(want[k], got[g]))
            tv = min(row // VALID, nv - 1)
            th = min(col // VALID, nh - 1)
            rs, cs = tv * VALID, th * VALID
            re_, ce = min(rs + TILE, bh), min(cs + TILE, bw)
            fv = rs + (MARGIN if tv == 0 else BORDER)
            lv = re_ - (MARGIN if tv + 1 == nv else BORDER)
            fh = cs + (MARGIN if th == 0 else BORDER)
            lh = ce - (MARGIN if th + 1 == nh else BORDER)
            if not (fv <= row < lv and fh <= col < lh):
                cnt['ppg'] += 1
                continue
            if rs + TILE > bh or cs + TILE > bw:
                cnt['tile_part'] += 1
                key = 'part'
            elif tv == 0 or th == 0 or tv + 1 == nv or th + 1 == nh:
                cnt['tile_marg'] += 1
                key = 'marg'
            else:
                cnt['tile_int'] += 1
                key = 'int'
            # distance to the nearest internal tile seam (a tile's BORDER edge)
            d = min(min(abs(col - (cs + BORDER)), abs(col - (ce - BORDER))),
                    min(abs(row - (rs + BORDER)), abs(row - (re_ - BORDER))))
            seam = '%s:%d' % (key, min(d, 9))
            seam_hist[seam] = seam_hist.get(seam, 0) + 1
        for k, v in cnt.items():
            buckets[k] = buckets.get(k, 0) + v
        total += sum(cnt.values())
        print('%-50s %8d %8d %8d %8d %8d %8d'
              % (name[:50], cnt['tile_int'], cnt['tile_marg'], cnt['tile_part'], cnt['ppg'], mx, lanes))
    print('%-50s %8d %8d %8d %8d %8s %8d'
          % ('TOTAL', buckets.get('tile_int', 0), buckets.get('tile_marg', 0),
             buckets.get('tile_part', 0), buckets.get('ppg', 0), '', total))
    print()
    print('distance from the nearest internal tile border (0 = the border pixel itself):')
    for k in sorted(seam_hist):
        print('   %-6s %d' % (k, seam_hist[k]))


main()
