"""Split the capture gate's residual by which algorithm wrote each differing lane.

`tests/oracle_pixels.rs::reconstructed_lanes_match_the_capture` compares every non-CFA lane of
each 640x480 window, with the tile grid at the frame phase. `rcd_demosaic` writes only its
tiles' *written ranges* (rcd.c:369-373); everything else keeps `demosaic_ppg`'s result
(rcd.c:126). Tiles overlap by `TILESIZE - TILEVALID = 20` rows and columns, so a row can belong
to two tiles - which is why this asks "does any tile write this pixel" rather than dividing the
row by the stride.

That matters: `cref/harness_mix.c` compiles `ppg.c` and `rcd.c` at different fast-math settings,
and `mix_ship_ieee` (RCD shipped, PPG IEEE) is exact against the capture while `mix_ieee_ship`
(RCD IEEE, PPG shipped) is 2,259,724 lanes out. So the gate's residual is entirely RCD's
arithmetic, and this script states the same thing in pixel terms.

    cargo build --release --example dump
    python cref/gatecost.py [exe] [fixture-substring ...]
"""

import json
import os
import re
import struct
import subprocess
import sys

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ieee.json')))
IN = os.path.join(D, 'gc_in.f32')
OUT = os.path.join(D, 'gc_out.f32')
RUST = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')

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


def fc(filters, row, col):
    return (filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3


def written_ranges(n, n_tiles):
    """`[first, last)` for every tile along one axis, as rcd.c:369-373 computes them."""
    out = []
    for t in range(n_tiles):
        start = t * VALID
        end = min(start + TILE, n)
        first = start + (MARGIN if t == 0 else BORDER)
        last = end - (MARGIN if t + 1 == n_tiles else BORDER)
        if last > first:
            out.append((first, last))
    return out


def main():
    def path(a):
        return a if os.path.isabs(a) else os.path.join(D, a)

    args = sys.argv[1:]
    exe = RUST
    if args and os.path.exists(path(args[0])):
        exe = path(args[0])
        args = args[1:]
    picks = args
    print('%-40s %8s %8s %8s %8s %8s' % ('fixture', 'gate', 'rcd', 'ppg', 'rcdulp', 'ppgulp'))
    tot = [0, 0, 0, 0, 0]
    for name in sorted(TABLE):
        if picks and not any(p in name for p in picks):
            continue
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        if [ow, oh] == [bw, bh]:
            continue  # not a windowed capture: the gate does not compare it
        text = open(p + '.json', encoding='utf-8', errors='replace').read()
        m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
        wx, wy = int(m.group(1)), int(m.group(2))
        ph, pw = (wy - margin) % VALID, (wx - margin) % VALID
        src = f32s(p + '.in.f32')
        want = f32s(p + '.out.f32')
        nw, nh = bw + pw, bh + ph
        buf = [0.0] * (nw * nh)
        for r in range(nh):
            sr = max(0, min(bh - 1, r - ph))
            for c in range(nw):
                sc = max(0, min(bw - 1, c - pw))
                buf[r * nw + c] = src[sr * bw + sc]
        with open(IN, 'wb') as f:
            f.write(struct.pack('<%df' % len(buf), *buf))
        subprocess.run([exe, IN, str(nw), str(nh), rec['filters'], repr(rec['scaler']), OUT,
                        str(rec['method'])], check=True, capture_output=True)
        got = f32s(OUT)
        os.unlink(OUT)
        os.unlink(IN)
        filters = int(rec['filters'], 16)
        rows = written_ranges(nh, 1 + (nh - 2 * BORDER - 1) // VALID)
        cols = written_ranges(nw, 1 + (nw - 2 * BORDER - 1) // VALID)
        gate = rcd = ppg = rcdulp = ppgulp = 0
        for py in range(oh):
            for px in range(ow):
                row, col = py + margin + ph, px + margin + pw
                inside = any(a <= row < b for a, b in rows) and any(a <= col < b for a, b in cols)
                for lane in range(3):
                    if lane == fc(filters, row, col):
                        continue
                    gate += 1
                    g = (row * nw + col) * 4 + lane
                    k = (py * ow + px) * 4 + lane
                    if struct.pack('<f', got[g]) == struct.pack('<f', want[k]):
                        continue
                    u = ulp(want[k], got[g])
                    if inside:
                        rcd += 1
                        rcdulp = max(rcdulp, u)
                    else:
                        ppg += 1
                        ppgulp = max(ppgulp, u)
        tot[0] += gate
        tot[1] += rcd
        tot[2] += ppg
        tot[3] = max(tot[3], rcdulp)
        tot[4] = max(tot[4], ppgulp)
        print('%-40s %8d %8d %8d %8d %8d' % (name[:40], gate, rcd, ppg, rcdulp, ppgulp))
    print('%-40s %8d %8d %8d %8d %8d' % ('TOTAL', tot[0], tot[1], tot[2], tot[3], tot[4]))
    print('\ngate residual %d = RCD %d (%.2f %%) + PPG %d (%.2f %%)'
          % (tot[1] + tot[2], tot[1], 100.0 * tot[1] / max(1, tot[1] + tot[2]),
             tot[2], 100.0 * tot[2] / max(1, tot[1] + tot[2])))


main()
