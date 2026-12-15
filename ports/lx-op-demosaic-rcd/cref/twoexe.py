"""Compare two harness builds lane for lane, with the tile grid at the *frame* phase, and
classify the differences by where `rcd_demosaic` would have written them.

With `cref/phaseshift_all.py` the unmodified source at the shipped flags reproduces every lane
of every windowed capture (P4-37 §2), and the IEEE build of the same source does not. This
script is that comparison made direct: pad the buffer up to the next grid origin, run both
builds on the padded buffer, and count which lanes separate them - and whether those lanes are
inside a tile's written range (`rcd`) or in PPG's surviving ring (`ppg`).

    python cref/twoexe.py harness_ship.exe harness_ieee.exe [fixture-substring ...]
"""

import json
import os
import struct
import subprocess
import sys

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
IN = os.path.join(D, 'two_in.f32')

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


def run(exe, in_path, w, h, filters, scaler, method, out_path):
    subprocess.run([exe, in_path, str(w), str(h), filters, repr(scaler), out_path, str(method)],
                   check=True, capture_output=True)
    got = f32s(out_path)
    os.unlink(out_path)
    return got


def main():
    def path(a):
        return a if os.path.isabs(a) else os.path.join(D, a)

    a_exe, b_exe = path(sys.argv[1]), path(sys.argv[2])
    picks = sys.argv[3:]
    print('%-50s %7s %8s %8s %8s' % ('fixture', 'differ', 'maxulp', 'rcd', 'ppg_ring'))
    tot = [0, 0, 0, 0]
    for name in sorted(TABLE):
        if picks and not any(p in name for p in picks):
            continue
        rec = TABLE[name]
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        ow, oh = rec['output_wh']
        margin = rec['margin']
        text = open(p + '.json', encoding='utf-8', errors='replace').read()
        import re
        m = re.search(r'"window"\s*:\s*\{[^}]*"x"\s*:\s*(\d+)\s*,\s*"y"\s*:\s*(\d+)', text)
        if m and [ow, oh] != [bw, bh]:
            wx, wy = int(m.group(1)), int(m.group(2))
            ox, oy = wx - margin, wy - margin
            ph, pw = oy % VALID, ox % VALID
        else:
            ph = pw = 0
        src = f32s(p + '.in.f32')
        if ph or pw:
            nw, nh = bw + pw, bh + ph
            buf = [0.0] * (nw * nh)
            for r in range(nh):
                sr = max(0, min(bh - 1, r - ph))
                for c in range(nw):
                    sc = max(0, min(bw - 1, c - pw))
                    buf[r * nw + c] = src[sr * bw + sc]
            with open(IN, 'wb') as f:
                f.write(struct.pack('<%df' % len(buf), *buf))
            in_path, w, h = IN, nw, nh
        else:
            in_path, w, h = p + '.in.f32', bw, bh
        ga = run(a_exe, in_path, w, h, rec['filters'], rec['scaler'], rec['method'],
                 os.path.join(D, 'two_a.f32'))
        gb = run(b_exe, in_path, w, h, rec['filters'], rec['scaler'], rec['method'],
                 os.path.join(D, 'two_b.f32'))
        if ph or pw:
            os.unlink(IN)
        lanes = min(len(ga), len(gb))
        nv = 1 + (h - 2 * BORDER - 1) // VALID
        nhh = 1 + (w - 2 * BORDER - 1) // VALID
        d = mx = inr = ring = 0
        for k in range(lanes):
            if struct.pack('<f', ga[k]) == struct.pack('<f', gb[k]):
                continue
            d += 1
            mx = max(mx, ulp(ga[k], gb[k]))
            px, lane = divmod(k, 4)
            row, col = divmod(px, w)
            tv = min(row // VALID, nv - 1)
            th = min(col // VALID, nhh - 1)
            rs, cs = tv * VALID, th * VALID
            re_, ce = min(rs + TILE, h), min(cs + TILE, w)
            fv = rs + (MARGIN if tv == 0 else BORDER)
            lv = re_ - (MARGIN if tv + 1 == nv else BORDER)
            fh = cs + (MARGIN if th == 0 else BORDER)
            lh = ce - (MARGIN if th + 1 == nhh else BORDER)
            if fv <= row < lv and fh <= col < lh:
                inr += 1
            else:
                ring += 1
        for i, v in enumerate((d, mx, inr, ring)):
            tot[i] += v
        print('%-50s %7d %8d %8d %8d' % (name[:50], d, mx, inr, ring))
    print('%-50s %7d %8d %8d %8d' % ('TOTAL', tot[0], tot[1], tot[2], tot[3]))


main()
