"""Does step 2's residual reach the output, or does step 4.1 overwrite it first?

A claim in the write-up needs checking: `lpf` aliases `PQ_Dir` (rcd.c:148) and step 4.1 overwrites
every lane it reads, so it is tempting to say step 2's differences are harmless. But step 3 reads
`lpf` *before* step 4.1 runs (`N_Est = cfa * (2*lpfi) / (eps + lpfi + lpf[...])`), so they should
propagate into `rgb[1]` and from there into the output.

This measures it: of the step-3 lanes that differ, how many sit at a pixel whose step-2 inputs
differ, and are the step-3 values consistent with feeding the port's own `lpf` through step 3's
expression?

    python cref/probe/step2prop.py <fixture> [tile_v] [tile_h]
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
W = 112


def bits(x):
    return struct.pack('<f', x)


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    name = sys.argv[1]
    tv = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    th = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    p = os.path.join(FIX, name)
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt

    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    dirs = [os.path.join(D, 'prop_ship'), os.path.join(D, 'prop_port')]
    for d in dirs:
        if os.path.isdir(d):
            for f in os.listdir(d):
                os.unlink(os.path.join(d, f))
        os.makedirs(d, exist_ok=True)
    for exe, d in ((os.path.join(D, 'trace_ship.exe'), dirs[0]), (PORT, dirs[1])):
        r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler),
                            d, str(tv), str(th)], capture_output=True)
        if r.returncode:
            raise SystemExit('%s failed' % os.path.basename(exe))

    lpf_s = load(os.path.join(dirs[0], 'lpf.f32'))
    lpf_p = load(os.path.join(dirs[1], 'lpf.f32'))
    g_s = load(os.path.join(dirs[0], 'g.f32'))
    g_p = load(os.path.join(dirs[1], 'g.f32'))

    lpf_bad = {i for i in range(len(lpf_s)) if bits(lpf_s[i]) != bits(lpf_p[i])}
    g_diff = [i for i in range(len(g_s)) if bits(g_s[i]) != bits(g_p[i])]
    print('%s: lpf %d differ, g %d differ' % (name[:40], len(lpf_bad), len(g_diff)))

    # For each differing step-3 pixel, are the `lpf` cells it reads among the differing ones?
    touched = 0
    for i in g_diff:
        row, col = divmod(i, W)
        lp = i // 2
        if lp in lpf_bad or (lp - W) in lpf_bad or (lp - 1) in lpf_bad or (lp + 1) in lpf_bad \
           or (lp + W) in lpf_bad:
            touched += 1
    print('  of those, %d (%.0f %%) read an lpf cell that differs'
          % (touched, 100.0 * touched / max(len(g_diff), 1)))


main()
