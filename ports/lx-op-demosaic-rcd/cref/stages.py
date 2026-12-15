"""Diff the port's stage planes against the shipped build's, one step at a time.

`cref/whereat.py` attributed P4-43's residual to writers and found it spread over all of them,
which says the first divergence is early - `VH_Dir` feeds step 3, and step 4.1 overwrites the low
pass step 3 read. This compares the planes themselves, in the order `rcd.c` computes them:

    cfa   step 0     (rcd.c:172-180)
    vh    step 1.2   (rcd.c:194-219)   reads cfa
    lpf   step 2     (rcd.c:221-231)   reads cfa
    g     step 3     (rcd.c:233-265)   reads cfa, lpf, vh
    pcd   step 4.0   (rcd.c:269-277)   reads cfa
    qcd   step 4.0
    pq    step 4.1   (rcd.c:279-287)   reads pcd, qcd (and overwrites lpf)
    r0a   step 4.2   (rcd.c:289-319)   reads g, pq
    r2a
    r0    step 4.3   (rcd.c:321-365)   reads g, vh, r0a, r2a
    r1
    r2

The first plane that differs is where the transcription stops matching, and every plane after it
is downstream of that. Only the lanes a step *writes* are compared: the shipped build reuses one
`rgb` buffer across tiles while the port's trace entry runs a single tile on a fresh scratch, so
an unwritten lane is not comparable and no step reads one before writing it.

The port's planes come from `examples/trace.rs`, the shipped ones from `cref/trace_ship.exe` (the
same source, `build.ninja`'s flags).

    python cref/stages.py <fixture> [tv] [th]
    python cref/stages.py --all <fixture>          # every full tile of the buffer
    python cref/stages.py --first <fixture>        # only the first plane that differs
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
PORT_EXE = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
SHIP_EXE = os.path.join(D, 'trace_ship.exe')
W = 112
VALID = 92
FULL = W * W
HALF = FULL // 2

STAGES = ['cfa', 'vh', 'lpf', 'g', 'pcd', 'qcd', 'pq', 'r0a', 'r2a', 'r0', 'r1', 'r2']


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def masks(tile_rows, tile_cols, filt):
    """The lanes each step writes, as index lists into the plane it writes."""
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
    # After step 4.3 each of `rgb[0]` and `rgb[2]` holds its seeded sites (step 0), step 4.2's
    # writes and step 4.3's, and `rgb[1]` holds the seeded green sites plus step 3's.
    for ch, key in ((0, 'r0'), (2, 'r2')):
        seeded = [row * W + col for row in range(tile_rows) for col in range(tile_cols)
                  if FC(row, col) == ch]
        out[key] = sorted(set(seeded) | set(out['r0a' if ch == 0 else 'r2a']) | set(out[key]))
    green = [row * W + col for row in range(tile_rows) for col in range(tile_cols)
             if FC(row, col) == 1]
    out['r1'] = sorted(set(green) | set(out['g']))
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    every = '--all' in sys.argv
    brief = '--first' in sys.argv
    name = args[0]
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

    tiles = [(0, 0)]
    if every:
        nv = 1 + (bh - 20 - 1) // VALID
        nh = 1 + (bw - 20 - 1) // VALID
        tiles = [(tv, th) for tv in range(nv) for th in range(nh)
                 if tv * VALID + W <= bh and th * VALID + W <= bw]

    dirs = [os.path.join(D, 'stages_ship'), os.path.join(D, 'stages_port')]
    for d in dirs:
        os.makedirs(d, exist_ok=True)

    print('%-50s %-6s %-5s %7s  %s' % (name[:50], 'tile', 'step', 'differ', 'of lanes'))
    for tv, th in tiles:
        for exe, d in ((SHIP_EXE, dirs[0]), (PORT_EXE, dirs[1])):
            r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                                d, str(tv), str(th)], capture_output=True)
            if r.returncode:
                raise SystemExit('%s failed: %s' % (os.path.basename(exe), r.stderr.decode()[:200]))
        mk = masks(W, W, filt)
        first = None
        for stage in STAGES:
            a = load(os.path.join(dirs[0], stage + '.f32'))
            b = load(os.path.join(dirs[1], stage + '.f32'))
            idx = mk[stage]
            differ = sum(1 for k in idx if struct.pack('<f', a[k]) != struct.pack('<f', b[k]))
            if differ and first is None:
                first = stage
            if brief and first is not None and stage != first:
                continue
            if brief and not differ:
                continue
            print('%-50s %-6s %-5s %7d  %6d' % ('', '%d,%d' % (tv, th), stage, differ, len(idx)))
        print()


main()
