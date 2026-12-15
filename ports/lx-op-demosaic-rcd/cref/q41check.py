"""Does gcc's `-ffast-math` lowering of step 4.1 reproduce the shipped plane, and does any plain
grouping?

`cref/probe/q41solve.c` enumerates the six groupings of `P_Stat` and `Q_Stat` with each operation
forced to its own rounding (`volatile`, built at `-O2` so nothing is reassociated). `q41.c` is the
source's own expression built with `build.ninja`'s flags. Both are fed the shipped build's own
`P_CDiff_Hpf`/`Q_CDiff_Hpf` planes, which are bit-exact.

If the plain enumeration finds no full match but the `-ffast-math` build finds one, the shipped
statement is gcc's lowering and not any grouping of the source - which is what P4-43 is about.

    python cref/q41check.py
"""

import json
import os
import re
import struct
import subprocess
import sys

CRATE = r'C:\dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
TRACE = os.path.join(D, 'trace_ship.exe')
OUT = os.path.join(D, 'q41trace')
PLAIN = os.path.join(D, 'probe', 'q41solve.exe')
FM = os.path.join(D, 'probe', 'q41.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def meta(path):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(path).read()))


def main():
    os.environ['PATH'] = r'C:\msys64\ucrt64\bin;' + os.environ.get('PATH', '')
    os.makedirs(OUT, exist_ok=True)
    print('%-50s %-10s %-10s' % ('fixture', 'plain', 'fast-math'))
    for name in sorted(TABLE):
        rec = TABLE[name]
        if rec['margin'] == 0:
            continue
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        filt = int(rec['filters'], 16) if isinstance(rec['filters'], str) else rec['filters']
        j = meta(p + '.json')
        ox, oy = j['window']['x'] - rec['margin'], j['window']['y'] - rec['margin']
        pad_r, pad_c = oy % 92, ox % 92
        src = open(p + '.in.f32', 'rb').read()
        vals = struct.unpack('<%df' % (len(src) // 4), src)
        if pad_r or pad_c:
            nw, nh = bw + pad_c, bh + pad_r
            out = [0.0] * (nw * nh)
            for r in range(nh):
                sr = max(0, min(bh - 1, r - pad_r))
                for c in range(nw):
                    sc = max(0, min(bw - 1, c - pad_c))
                    out[r * nw + c] = vals[sr * bw + sc]
            inp = os.path.join(D, 'q41in.f32')
            with open(inp, 'wb') as fh:
                fh.write(struct.pack('<%df' % len(out), *out))
        else:
            inp, nw, nh = p + '.in.f32', bw, bh
        r = subprocess.run([TRACE, inp, str(nw), str(nh), hex(filt), repr(rec['scaler']),
                            OUT, '0', '0'], capture_output=True)
        if r.returncode:
            print('%-50s trace failed' % name[:50])
            continue
        a = subprocess.run([PLAIN, OUT, hex(filt), '112', '112'], capture_output=True, text=True)
        plain = max(int(m) for m in re.findall(r':(\d+)  Q\+P', a.stdout) or ['0'])
        b = subprocess.run([FM, OUT, hex(filt), '112', '112'], capture_output=True, text=True)
        m = re.search(r': (\d+) of (\d+) differ', b.stdout)
        fm = int(m.group(1)) if m else -1
        print('%-50s %-10s %-10s' % (name[:50], '%d best' % plain, '%d differ' % fm))


main()
