"""Run every windowed capture with the buffer padded to the frame's tile phase.

`cref/phaseshift.py` on one fixture. This is the same measurement over the whole set, and it
is the one that says whether the residual is geometry rather than arithmetic: with the buffer's
top-left padded by `origin % 92`, the tile grid starts where the frame's did and the lanes
inside the written region should be exact.

    python cref/phaseshift_all.py harness_ship.exe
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
TMP = os.path.join(D, 'psa_tmp.f32')
BUF = os.path.join(D, 'psa_in.f32')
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
    tot_pad = tot_nopad = tot = 0
    print('%-50s %9s %9s %9s' % ('fixture', 'pad=0', 'pad=none', 'lanes'))
    for name in sorted(TABLE):
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        text = open(p + '.json', encoding='utf-8', errors='replace').read()
        m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
        if not m or [ow, oh] == [bw, bh]:
            continue
        wx, wy = int(m.group(1)), int(m.group(2))
        oy, ox = wy - margin, wx - margin
        src = f32s(p + '.in.f32')
        want = f32s(p + '.out.f32')
        lanes = min(rec['lanes'], len(want))
        counts = []
        for ph, pw in ((oy % VALID, ox % VALID), (0, 0)):
            nw, nh = bw + pw, bh + ph
            out = [0.0] * (nw * nh)
            for r in range(nh):
                sr = max(0, min(bh - 1, r - ph))
                for c in range(nw):
                    sc = max(0, min(bw - 1, c - pw))
                    out[r * nw + c] = src[sr * bw + sc]
            with open(BUF, 'wb') as f:
                f.write(struct.pack('<%df' % len(out), *out))
            subprocess.run([exe, BUF, str(nw), str(nh), rec['filters'], repr(rec['scaler']),
                            TMP, str(rec['method'])], check=True, capture_output=True)
            got = f32s(TMP)
            os.unlink(TMP)
            d = 0
            for k in range(lanes):
                px, lane = divmod(k, 4)
                py, pxx = divmod(px, ow)
                g = ((py + margin + ph) * nw + pxx + margin + pw) * 4 + lane
                if struct.pack('<f', want[k]) != struct.pack('<f', got[g]):
                    d += 1
            counts.append(d)
        os.unlink(BUF)
        tot_pad += counts[0]
        tot_nopad += counts[1]
        tot += lanes
        print('%-50s %9d %9d %9d' % (name[:50], counts[0], counts[1], lanes))
    print('%-50s %9d %9d %9d' % ('TOTAL', tot_pad, tot_nopad, tot))


main()
