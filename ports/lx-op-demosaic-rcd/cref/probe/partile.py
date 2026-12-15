"""Diff the port's stage planes against the shipped build's for *any* tile, partial ones included.

`cref/stages.py` restricts itself to full tiles (`tv*92 + 112 <= height`), because a partial tile
reads scratch the source never clears. The shipped oracle build zeroes its scratch
(`dt_alloc_aligned`), and the port clears its own for a partial tile, so the two are comparable
there too - and the digest gate's residual now lives entirely in those tiles: the nine windowed
captures are exact at the frame phase, and every remaining lane is on a synthetic full frame whose
right and bottom tiles are clipped.

    python cref/probe/partile.py <fixture> <tv> <th>
    python cref/probe/partile.py <fixture>            # every tile, partial ones marked
"""

import json
import os
import re
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
SHIP = os.path.join(D, 'trace_ship.exe')
W = 112
VALID = 92
STAGES = ['cfa', 'vh', 'lpf', 'g', 'pcd', 'qcd', 'pq', 'r0a', 'r2a', 'r0', 'r1', 'r2']
STEP = {
    'cfa': '0     populate', 'vh': '1.2   VH_Dir', 'lpf': '2     low pass',
    'g': '3     green at R/B', 'pcd': '4.0   P_CDiff_Hpf', 'qcd': '4.0   Q_CDiff_Hpf',
    'pq': '4.1   PQ_Dir', 'r0a': '4.2   R at B', 'r2a': '4.2   B at R',
    'r0': '4.3   R (final)', 'r1': '3+4.3 G (final)', 'r2': '4.3   B (final)',
}


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def masks(tile_rows, tile_cols, filt):
    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    out = {k: [] for k in STAGES}
    for row in range(tile_rows):
        for col in range(tile_cols):
            out['cfa'].append(row * W + col)
    for row in range(4, max(tile_rows - 4, 0)):
        for col in range(4, max(tile_cols - 4, 0)):
            out['vh'].append(row * W + col)
    for row in range(2, max(tile_rows - 2, 0)):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        for col in range(start, max(tile_cols - 2, 0), 2):
            out['lpf'].append(indx // 2)
            indx += 2
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        for col in range(start, max(tile_cols - 4, 0), 2):
            out['g'].append(indx)
            indx += 2
    for row in range(3, max(tile_rows - 3, 0)):
        indx = row * W + 3
        for col in range(3, max(tile_cols - 3, 0), 2):
            out['pcd'].append(indx // 2)
            out['qcd'].append(indx // 2)
            indx += 2
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        for col in range(start, max(tile_cols - 4, 0), 2):
            out['pq'].append(indx // 2)
            out['r0a'].append(indx)
            out['r2a'].append(indx)
            indx += 2
    for row in range(4, max(tile_rows - 4, 0)):
        start = 4 + (FC(row, 1) & 1)
        indx = row * W + start
        for col in range(start, max(tile_cols - 4, 0), 2):
            out['r0'].append(indx)
            out['r2'].append(indx)
            indx += 2
    for ch, key in ((0, 'r0'), (2, 'r2')):
        seeded = [row * W + col for row in range(tile_rows) for col in range(tile_cols)
                  if FC(row, col) == ch]
        out[key] = sorted(set(seeded) | set(out['r0a' if ch == 0 else 'r2a']) | set(out[key]))
    green = [r * W + c for r in range(tile_rows) for c in range(tile_cols) if FC(r, c) == 1]
    out['r1'] = sorted(set(green) | set(out['g']))
    return out


def main():
    name = sys.argv[1]
    p = os.path.join(FIX, name)
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    if 'window' in meta:
        bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    else:
        bw, bh = meta['input']['width'], meta['input']['height']
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt

    nv = 1 + (bh - 20 - 1) // VALID
    nh = 1 + (bw - 20 - 1) // VALID
    if len(sys.argv) > 2:
        tiles = [(int(sys.argv[2]), int(sys.argv[3]))]
    else:
        tiles = [(tv, th) for tv in range(nv) for th in range(nh)]

    dirs = [os.path.join(D, 'pt_ship'), os.path.join(D, 'pt_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)

    print('%s %dx%d: %d x %d tiles' % (name, bw, bh, nv, nh))
    totals = {k: 0 for k in STAGES}
    for tv, th in tiles:
        rs, cs = tv * VALID, th * VALID
        tr = min(rs + W, bh) - rs
        tc = min(cs + W, bw) - cs
        tag = 'full' if tr == W and tc == W else 'PART %dx%d' % (tr, tc)
        for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
            r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                                d, str(tv), str(th)], capture_output=True)
            if r.returncode:
                print('  tile %d,%d  %s FAILED %s' % (tv, th, os.path.basename(exe),
                                                      r.stderr.decode()[:120]))
                break
        else:
            mk = masks(tr, tc, filt)
            parts = []
            for stage in STAGES:
                a = load(os.path.join(dirs[0], stage + '.f32'))
                b = load(os.path.join(dirs[1], stage + '.f32'))
                idx = mk[stage]
                d0 = sum(1 for k in idx
                         if struct.pack('<f', a[k]) != struct.pack('<f', b[k]))
                totals[stage] += d0
                if d0:
                    parts.append('%s=%d/%d' % (stage, d0, len(idx)))
            print('  tile %d,%-2d %-11s %s' % (tv, th, tag, ' '.join(parts) if parts else 'exact'))
    print()
    print('%-20s %10s' % ('step', 'differ'))
    for k in STAGES:
        print('%-20s %10d' % (STEP[k], totals[k]))


main()
