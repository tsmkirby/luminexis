"""Is the residual against the capture a tile-phase artefact?

`cref/real_tu.obj` is `introspection_demosaic.c` (which is `iop/demosaic.c` plus every
`iop/demosaicing/*.c`) compiled with the exact `build.ninja` command, and its `.text` is
**byte identical** to the shipped `CMakeFiles/demosaic.dir/introspection_demosaic.c.obj`. So
`rcd_demosaic` in the harness *is* the shipped `rcd_demosaic`, instruction for instruction, and
the 55,062 differing lanes cannot be a lowering difference.

What differs is the geometry the harness feeds it. `rcd_demosaic` tiles from the origin of the
buffer it is handed:

    rowStart = tile_vertical * 92,  colStart = tile_horizontal * 92

and treats tile 0's outer edge with `RCD_MARGIN` and the last tile with a clipped partial tile.
A capture is a 640x480 window at some `(x, y)` of a full frame, stored with 16 pixels of real
neighbourhood around it. Running the algorithm on that standalone buffer starts the tile grid
at window row 0, whereas darktable started it at frame row 0 - and unless the window origin is
a multiple of 92, those grids are out of phase.

This script measures that: for every differing lane it reports the distance to the nearest
tile boundary under the *frame* phase and under the *buffer* phase. If the residual is a phase
artefact the frame-phase distances cluster at the tile edges and the buffer-phase ones do not.

    python cref/phase.py <exe> <fixture>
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
TMP = os.path.join(D, 'phase_tmp.f32')

VALID = 92
BORDER = 10


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def phase_distance(buf_coord, frame_origin):
    """Distance into the current 92-pixel stride interval, from the written edge."""
    frame = buf_coord + frame_origin
    # A written region is [92k + 10, 92k + 102); report the distance from the nearer edge.
    off = frame % VALID
    return min(abs(off - BORDER), abs(off - (VALID - BORDER)), abs((off + VALID) % VALID - BORDER))


def main():
    exe = sys.argv[1]
    if not os.path.isabs(exe):
        cand = os.path.join(D, exe)
        exe = cand if os.path.exists(cand) else os.path.join(CRATE, 'target', 'release', 'examples', exe)
    name = sys.argv[2]
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    src = json.load(open(p + '.json'.replace('.json', ''), encoding='utf-8', errors='replace')) if False else None
    bw, bh = rec['buffer_wh']
    ow, oh = rec['output_wh']
    margin = rec['margin']
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
    subprocess.run([exe] + args, check=True, capture_output=True)
    got = f32s(TMP)
    os.unlink(TMP)
    want = f32s(p + '.out.f32')
    lanes = min(rec['lanes'], len(want))

    # The window origin inside the full frame, from the capture JSON.
    text = open(p + '.json', encoding='utf-8', errors='replace').read()
    import re
    m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
    wx, wy = (int(m.group(1)), int(m.group(2))) if m else (0, 0)
    print('%s: window origin (%d, %d) in the frame; %d mod 92 = %d (row), %d (col)'
          % (name, wx, wy, wy, wy % VALID, wx % VALID))

    windowed = [ow, oh] != [bw, bh]
    if not windowed:
        print('  not a windowed capture: the buffer *is* the frame, so there is one phase')
        return
    hist_frame = {}
    hist_buf = {}
    n = 0
    for k in range(lanes):
        px, lane = divmod(k, 4)
        py, pxx = divmod(px, ow)
        g = ((py + margin) * bw + pxx + margin) * 4 + lane
        if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
            continue
        n += 1
        # buffer coordinates of this pixel: the compare window starts `margin` inside.
        brow, bcol = py + margin, pxx + margin
        df = min(phase_distance(brow, wy), phase_distance(bcol, wx))
        db = min(phase_distance(brow, 0), phase_distance(bcol, 0))
        hist_frame[min(df, 12)] = hist_frame.get(min(df, 12), 0) + 1
        hist_buf[min(db, 12)] = hist_buf.get(min(db, 12), 0) + 1
    print('  %d differing lanes' % n)
    print('  distance to the nearest written-region edge,  capped at 12')
    print('    d   frame phase   buffer phase')
    for d in range(13):
        print('   %2d   %10d   %12d' % (d, hist_frame.get(d, 0), hist_buf.get(d, 0)))


main()
