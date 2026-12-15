"""The residual table behind `docs/tasks/P4-30-result.md`.

Three columns per fixture, all at tolerance 0:

  port vs capture      the port against darktable's own stored output;
  port vs IEEE source  the port against a reproducible build of darktable's own demosaic
                       sources (`cref/harness_ieee.exe`), so zero means bit-identical;
  ship vs capture      that same source built with the flags the shipped plugin used, against
                       the capture - the floor set by the reference compiler.

    ./cref/build.sh
    cargo build --release --example dump
    python cref/table.py > cref/table.txt
"""

import json
import os
import re
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ieee.json')))
TMP = os.path.join(D, 'table_tmp.f32')


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def run(exe, args):
    subprocess.run([exe] + args, check=True, capture_output=True)
    out = f32s(TMP)
    os.unlink(TMP)
    return out


def main():
    print('%-50s %8s %9s %8s %8s %6s %7s %7s %8s' % (
        'fixture', 'lanes', 'port~cap', 'maxulp', '<=4ulp', 'IEEE', 'ship~cap', 'shipul', 'sampled'))
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
        port = run(os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe'), args)
        ieee = run(os.path.join(D, 'harness_ieee.exe'), args)
        ship = run(os.path.join(D, 'harness_ship.exe'), args)
        want = f32s(p + '.out.f32')
        filt = int(rec['filters'], 16)
        windowed = [ow, oh] != [bw, bh]
        lanes = min(rec['lanes'], len(want))
        # How many lanes the reference build changes from the reproducible one.
        ieee_diff = sum(1 for i in range(len(port)) if struct.pack('<f', port[i]) != struct.pack('<f', ieee[i]))
        d = mx = le4 = 0
        shipd = shipmax = 0
        sampled_bad = sampled_n = 0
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
            a, b = want[k], port[g]
            if struct.pack('<f', a) != struct.pack('<f', b):
                d += 1
                u = ulp(a, b)
                mx = max(mx, u)
                if u <= 4:
                    le4 += 1
            s = ship[g]
            if struct.pack('<f', a) != struct.pack('<f', s):
                shipd += 1
                shipmax = max(shipmax, ulp(a, s))
            if windowed:
                site = (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3
                if lane == site:
                    sampled_n += 1
                    if struct.pack('<f', a) != struct.pack('<f', b):
                        sampled_bad += 1
        sampled = '%d/%d' % (sampled_n - sampled_bad, sampled_n) if sampled_n else '-'
        print('%-50s %8d %9d %8d %8d %6d %7d %7d %8s' % (
            name[:50], lanes, d, mx, le4, ieee_diff, shipd, shipmax, sampled))


main()
