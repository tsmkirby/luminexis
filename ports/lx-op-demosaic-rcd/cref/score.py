"""Run every fixture through a build of the C reference and count differing lanes.

The oracle in `cref/harness.c` is darktable's own sources recompiled. This script takes any
driver that speaks the harness's command line - `harness_ship.exe`, `harness_ieee.exe`, the
`shipped.exe` that calls the shipped object's bytes, or the port's `dump.exe` - and scores it
against the captures, both at the window's own tile phase and at the frame's.

    python cref/score.py shipped.exe
    python cref/score.py harness_ieee.exe --frame      # pad to the frame's grid phase
    python cref/score.py <exe> [fixture-substring ...]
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
SERVED = os.path.join(D, 'served.txt')
VALID = 92


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def meta(path):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(path).read()))


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def main():
    exe = sys.argv[1]
    if not os.path.isabs(exe) and not os.path.dirname(exe):
        exe = os.path.join(D, exe)
    frame = '--frame' in sys.argv
    only = None
    for i, a in enumerate(sys.argv):
        if a == '--methods':
            only = {int(x) for x in sys.argv[i + 1].split(',')}
    picks = [a for a in sys.argv[2:] if not a.startswith('--') and not a.replace(',', '').isdigit()]
    names = [l.strip() for l in open(SERVED) if l.strip()]
    if picks:
        names = [n for n in names if any(p in n for p in picks)]
    tmp = os.path.join(D, 'score_tmp.f32')
    buf = os.path.join(D, 'score_in.f32')
    total = lanes_total = 0
    print('%s%s' % (os.path.basename(exe), '   (frame phase)' if frame else ''))
    print('%-52s %9s %9s %10s' % ('fixture', 'differ', 'maxulp', 'lanes'))
    for name in names:
        p = os.path.join(FIX, name)
        j = meta(p + '.json')
        if 'window' in j:
            m = int(j.get('in_margin', 0))
            bw = j['window']['w'] + 2 * m
            bh = j['window']['h'] + 2 * m
            ow, oh = j['window']['w'], j['window']['h']
            margin = m
            wx, wy = j['window']['x'], j['window']['y']
        else:
            bw, bh = j['input']['width'], j['input']['height']
            ow, oh = bw, bh
            margin = 0
            wx = wy = None
        pm = [x['v'] for x in j['input']['processed_maximum']]
        scaler = max(1.0, max(pm[:3]))
        filt = j['input']['filters']
        filt = int(filt, 16) if isinstance(filt, str) else filt
        committed = int.from_bytes(bytes.fromhex(j['commit_data_hex'][16:24]), 'little',
                                   signed=True)
        meth = committed & ~2048
        if only is not None and meth not in only:
            continue
        want = f32s(p + '.out.f32')
        lanes = min(len(want), ow * oh * 4)

        in_path, w, h, pad_r, pad_c = p + '.in.f32', bw, bh, 0, 0
        if frame and wx is not None:
            ox, oy = wx - margin, wy - margin
            # RCD's tile grid starts at the origin of the buffer it is handed, so replaying a
            # window at the *frame's* phase means extending the buffer up-left by the frame
            # origin modulo the tile stride (rcd.c:154, TILEVALID = 92).
            pad_r, pad_c = oy % VALID, ox % VALID
            if pad_r or pad_c:
                src = f32s(p + '.in.f32')
                nw, nh = bw + pad_c, bh + pad_r
                out = [0.0] * (nw * nh)
                for r in range(nh):
                    sr = max(0, min(bh - 1, r - pad_r))
                    for c in range(nw):
                        sc = max(0, min(bw - 1, c - pad_c))
                        out[r * nw + c] = src[sr * bw + sc]
                with open(buf, 'wb') as fh:
                    fh.write(struct.pack('<%df' % len(out), *out))
                in_path, w, h = buf, nw, nh

        r = subprocess.run([exe, in_path, str(w), str(h), hex(filt), repr(scaler), tmp,
                            str(meth)], capture_output=True)
        if r.returncode:
            print('%-52s   REFUSED %s' % (name[:52], r.stderr.decode()[:60].strip()))
            continue
        got = f32s(tmp)
        os.unlink(tmp)
        if frame and (pad_r or pad_c):
            os.unlink(buf)
        d = mx = 0
        for k in range(lanes):
            px, lane = divmod(k, 4)
            py, pxx = divmod(px, ow)
            g = ((py + margin + pad_r) * w + pxx + margin + pad_c) * 4 + lane
            if struct.pack('<f', want[k]) == struct.pack('<f', got[g]):
                continue
            d += 1
            mx = max(mx, ulp(want[k], got[g]))
        total += d
        lanes_total += lanes
        print('%-52s %9d %9d %10d' % (name[:52], d, mx, lanes))
    print('%-52s %9d %9s %10d' % ('TOTAL', total, '', lanes_total))


main()
