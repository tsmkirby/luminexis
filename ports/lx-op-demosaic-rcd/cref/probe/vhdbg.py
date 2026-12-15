"""Why does `cref/probe/vh1.py`'s Python mirror not reproduce the port's own `VH_Dir`?

A mirror that is off by ~500 lanes where the port is only 318 from the shipped build cannot be
used to solve anything, so this prints the first lanes the mirror and the port disagree on, with
the values, and the `V_Stat`/`H_Stat`/ratio that each implies.

    python cref/probe/vhdbg.py <fixture> [tile_v] [tile_h]
"""

import json
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vh1  # noqa: E402

CRATE = vh1.CRATE
FIX = vh1.FIX
D = vh1.D
W = vh1.W


def main():
    name = sys.argv[1]
    tv = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    th = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    p = os.path.join(FIX, name)
    import re
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    if 'window' in meta:
        bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    else:
        bw, bh = meta['input']['width'], meta['input']['height']
    row_start, col_start = tv * 92, th * 92
    tile_rows = min(min(row_start + W, bh) - row_start, W)
    tile_cols = min(min(col_start + W, bw) - col_start, W)

    cfa = vh1.load(os.path.join(D, 'vh1_ship', 'cfa.f32'))
    port = vh1.load(os.path.join(D, 'vh1_port', 'vh.f32'))
    ship = vh1.load(os.path.join(D, 'vh1_ship', 'vh.f32'))
    got = vh1.vh_plane(cfa, tile_rows, tile_cols, 'r', 'r', 'V+H')

    shown = 0
    for row in range(4, tile_rows - 4):
        for col in range(4, tile_cols - 4):
            k = row * W + col
            if vh1.bits(got[k]) == vh1.bits(port[k]):
                continue
            print('[%3d,%3d] model %-14r port %-14r ship %-14r' % (row, col, got[k], port[k], ship[k]))
            shown += 1
            if shown >= 10:
                return
    print('mirror reproduces the port exactly')


main()
