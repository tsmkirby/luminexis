"""Is the stage-trace harness's arithmetic the shipped object's?

`cref/trace_ship.exe` is `rcd.c` with trace calls inserted, compiled with the same flags. Inserting
calls can change gcc's decisions, so before its dumped planes are used as an oracle for a
statement, its whole-buffer output has to be identical to `shipped.exe` (which links the shipped
object's own bytes). This compares them at the frame phase over every served fixture.

    python cref/tracecheck.py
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
TMP = os.path.join(D, 'tracecheck_tmp.f32')
OUT = os.path.join(D, 'tracecheck_ship.f32')
VALID = 92


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def meta(path):
    import re
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(path).read()))


def main():
    os.environ['PATH'] = r'C:\msys64\ucrt64\bin;' + os.environ.get('PATH', '')
    total = lanes = 0
    print('%-52s %8s %9s' % ('fixture', 'differ', 'lanes'))
    for name in sorted(TABLE):
        rec = TABLE[name]
        if rec['margin'] == 0:
            continue
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        j = meta(p + '.json')
        # The frame phase, as `score.py --frame` does it: extend the buffer up-left.
        ox, oy = j['window']['x'] - rec['margin'], j['window']['y'] - rec['margin']
        pad_r, pad_c = oy % VALID, ox % VALID
        src = f32s(p + '.in.f32')
        if pad_r or pad_c:
            nw, nh = bw + pad_c, bh + pad_r
            out = [0.0] * (nw * nh)
            for r in range(nh):
                sr = max(0, min(bh - 1, r - pad_r))
                for c in range(nw):
                    sc = max(0, min(bw - 1, c - pad_c))
                    out[r * nw + c] = src[sr * bw + sc]
            inp, w, h = os.path.join(D, 'tracecheck_in.f32'), nw, nh
            with open(inp, 'wb') as fh:
                fh.write(struct.pack('<%df' % len(out), *out))
        else:
            inp, w, h = p + '.in.f32', bw, bh

        args = [inp, str(w), str(h), rec['filters'], repr(rec['scaler'])]
        os.makedirs(os.path.join(D, 'tracecheck'), exist_ok=True)
        subprocess.run([os.path.join(D, 'trace_ship.exe')] + args
                       + [os.path.join(D, 'tracecheck'), '0', '0'],
                       check=True, capture_output=True)
        # `trace_ship` writes only one tile's planes; its whole output is `out.f32`.
        a = f32s(os.path.join(D, 'tracecheck', 'out.f32'))
        subprocess.run([os.path.join(D, 'shipped.exe')] + args + [OUT, str(rec['method'])],
                       check=True, capture_output=True)
        b = f32s(OUT)
        n = min(len(a), len(b))
        d = sum(1 for k in range(n) if struct.pack('<f', a[k]) != struct.pack('<f', b[k]))
        total += d
        lanes += n
        print('%-52s %8d %9d' % (name[:52], d, n))
    print('%-52s %8d %9d' % ('TOTAL', total, lanes))


main()
