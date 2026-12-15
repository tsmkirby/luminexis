"""Does the residual come from the tile grid's phase?

`cref/real_tu.obj` - `introspection_demosaic.c`, which is `iop/demosaic.c` plus every
`iop/demosaicing/*.c`, compiled with the exact `build.ninja` command - has a `.text` section
**byte identical** to the shipped `CMakeFiles/demosaic.dir/introspection_demosaic.c.obj`. So a
harness built from the same sources runs the shipped `rcd_demosaic` instruction for
instruction, and the 55,062 differing lanes cannot be a lowering difference.

What a harness cannot reproduce by construction is the tiling *phase*. `rcd_demosaic` tiles
from the origin of the buffer it is handed:

    rowStart = tile_vertical * RCD_TILEVALID      RCD_TILEVALID = 92

and treats tile 0's outer edge with `RCD_MARGIN = 9` instead of `RCD_BORDER = 10`. A capture is
a 640x480 window at `(x, y)` of an 8268x5520 frame plus 16 pixels of real neighbourhood; the
module that produced it tiled from the *frame* origin, so the window's pixels lay wherever
they lay in that grid. Running the algorithm on the standalone 672x512 buffer starts the grid
at buffer row 0 - a different phase unless the window's origin is a multiple of 92.

This script pads the buffer at the top-left by `origin % 92`, so the grid starts where the
frame's did, and re-runs the same binary over it.

    python cref/phaseshift.py <exe> <fixture> [pad|nopad]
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
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
TMP = os.path.join(D, 'shift_tmp.f32')
BUF = os.path.join(D, 'shift_in.f32')
VALID = 92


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
    name = sys.argv[2]
    pad = (len(sys.argv) < 4) or sys.argv[3] == 'pad'
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    ow, oh = rec['output_wh']
    margin = rec['margin']

    text = open(p + '.json', encoding='utf-8', errors='replace').read()
    m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
    if not m:
        print('%s: no window; not a windowed capture' % name)
        return
    wx, wy = int(m.group(1)), int(m.group(2))
    if [ow, oh] == [bw, bh]:
        print('%s: synthetic whole-frame capture, one phase by construction' % name)
        return
    # The stored buffer starts `margin` outside the window.
    oy, ox = wy - margin, wx - margin
    ph, pw = (oy % VALID, ox % VALID) if pad else (0, 0)
    print('%s  window at frame (%d, %d), buffer at (%d, %d); %d %% 92 = %d, %d %% 92 = %d'
          % (name, wx, wy, ox, oy, oy, oy % VALID, ox, ox % VALID))
    print('  padding the buffer by %d rows and %d columns%s'
          % (ph, pw, '' if pad else ' (disabled)'))

    src = f32s(p + '.in.f32')
    nw, nh = bw + pw, bh + ph
    out = [0.0] * (nw * nh)
    for r in range(nh):
        sr = max(0, min(bh - 1, r - ph))
        for c in range(nw):
            sc = max(0, min(bw - 1, c - pw))
            out[r * nw + c] = src[sr * bw + sc]
    with open(BUF, 'wb') as f:
        f.write(struct.pack('<%df' % len(out), *out))

    args = [BUF, str(nw), str(nh), rec['filters'], repr(rec['scaler']), TMP, str(rec['method'])]
    subprocess.run([exe] + args, check=True, capture_output=True)
    got = f32s(TMP)
    os.unlink(TMP)
    os.unlink(BUF)
    want = f32s(p + '.out.f32')
    lanes = min(rec['lanes'], len(want))

    d = mx = 0
    for k in range(lanes):
        px, lane = divmod(k, 4)
        py, pxx = divmod(px, ow)
        g = ((py + margin + ph) * nw + pxx + margin + pw) * 4 + lane
        if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
            continue
        d += 1
        mx = max(mx, ulp(want[k], got[g]))
    print('  %d of %d lanes differ, max %d ulp' % (d, lanes, mx))


main()
