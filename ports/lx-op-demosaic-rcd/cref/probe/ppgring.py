"""PPG alone at RCD's own margin: the port's `demosaic_ppg` against the shipped object's.

`rcd.c:126` runs PPG with `margin = RCD_BORDER = 10` before RCD's tiles, and PPG's result survives
outside every tile's written range - which is where the digest gate's residual now is. PPG at
`margin = 100000` (the history's own PPG choice) is already exact, measured by
`cref/probe/ppgab.py`; this measures the `margin = 10` configuration, which exercises PPG's pass-2
`i == border` jump.

    python cref/probe/ppgring.py <fixture> [margin] [max-print]
    python cref/probe/ppgring.py --all [margin]
"""

import json
import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'ppgonly.exe')
SHIP = os.path.join(D, 'ppg_shipped.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    return abs(struct.unpack('<i', struct.pack('<f', a))[0] -
               struct.unpack('<i', struct.pack('<f', b))[0])


def one(name, margin, limit):
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    a_p = os.path.join(D, 'ppgring_port.f32')
    b_p = os.path.join(D, 'ppgring_ship.f32')
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler'])]
    subprocess.run([PORT] + args + [a_p, str(margin)], check=True, capture_output=True)
    subprocess.run([SHIP] + args + [b_p, str(margin)], check=True, capture_output=True)
    got = f32s(a_p)
    want = f32s(b_p)
    os.unlink(a_p)
    os.unlink(b_p)

    hist = {}
    shown = 0
    total = 0
    mx = 0
    # Only the lanes PPG's answer survives in: outside every RCD tile's written range
    # (rcd.c:369-373). Inside it RCD overwrites PPG, so a difference there cannot reach `out`
    # and does not belong in the digest gate's residual - which is what `cref/probe/pixmap.py`
    # attributes to `rcd` or `ppg`.
    TILE, BORDER, MARGIN, VALID = 112, 10, 9, 92
    nv = 1 + (bh - 2 * BORDER - 1) // VALID
    nh = 1 + (bw - 2 * BORDER - 1) // VALID

    def ranges(n, nt):
        out = []
        for t in range(nt):
            s = t * VALID
            e = min(s + TILE, n)
            out.append((s + (MARGIN if t == 0 else BORDER),
                        e - (MARGIN if t + 1 == nt else BORDER)))
        return out

    rrow = ranges(bh, nv)
    rcol = ranges(bw, nh)

    def in_rcd(row, col):
        return (any(a <= row < b for a, b in rrow)
                and any(a <= col < b for a, b in rcol))

    for k in range(min(len(got), len(want))):
        if struct.pack('<f', got[k]) == struct.pack('<f', want[k]):
            continue
        px, lane = divmod(k, 4)
        row, col = divmod(px, bw)
        if in_rcd(row, col):
            continue
        total += 1
        edge = min(row, bh - 1 - row, col, bw - 1 - col)
        u = ulp(got[k], want[k])
        mx = max(mx, u)
        hist[(min(edge, 8), lane)] = hist.get((min(edge, 8), lane), 0) + 1
        if shown < limit:
            shown += 1
            print('    row %3d col %3d lane %d edge %d  port %-15r ship %-15r %d ulp'
                  % (row, col, lane, edge, got[k], want[k], u))
    print('%-58s margin %-6d %6d lanes differ, max %d ulp' % (name[:58], margin, total, mx))
    if hist and shown:
        print('    by edge distance and lane: %s'
              % ', '.join('%s/l%d:%d' % (k[0], k[1], v) for k, v in sorted(hist.items())))
    return total


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    margin = int(args[-1]) if args and args[-1].isdigit() else 10
    names = sorted(TABLE) if '--all' in sys.argv else [args[0]]
    grand = 0
    for name in names:
        grand += one(name, margin, 8 if '--all' not in sys.argv else 0)
    print()
    print('total %d lanes differ at margin %d over %d fixtures' % (grand, margin, len(names)))


main()
