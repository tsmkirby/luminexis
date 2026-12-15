"""Is `trace_ship.exe` the same program as `harness_ship.exe`?

`cref/stages.py` uses the traced build's planes as the oracle for each statement, so the traced
build has to answer exactly as the untraced one does. The trace calls are inserted at step
boundaries, outside every loop that carries arithmetic, so gcc's lowering of the loop bodies
should be untouched - but that is an argument, not a measurement.

This runs both builds over one buffer and compares their whole output.

    python cref/tracecheck2.py [fixture]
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
NAME = sys.argv[1] if len(sys.argv) > 1 else 'canon_r6__corpus-canon-r6'


def f32s(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    os.environ['PATH'] = r'C:\msys64\ucrt64\bin;' + os.environ.get('PATH', '')
    p = os.path.join(FIX, NAME)
    meta = json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p + '.json').read()))
    m = int(meta.get('in_margin', 0))
    bw, bh = meta['window']['w'] + 2 * m, meta['window']['h'] + 2 * m
    pm = [x['v'] for x in meta['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    filt = meta['input']['filters']
    filt = int(filt, 16) if isinstance(filt, str) else filt
    args = [p + '.in.f32', str(bw), str(bh), hex(filt), repr(scaler)]

    d = os.path.join(D, 'tracecheck2')
    os.makedirs(d, exist_ok=True)
    subprocess.run([os.path.join(D, 'trace_ship.exe')] + args + [d, '0', '0'], check=True,
                   capture_output=True)
    a = f32s(os.path.join(d, 'out.f32'))
    b_path = os.path.join(D, 'tracecheck2_harness.f32')
    subprocess.run([os.path.join(D, 'harness_ship.exe')] + args + [b_path], check=True,
                   capture_output=True)
    b = f32s(b_path)
    n = min(len(a), len(b))
    differ = sum(1 for k in range(n) if struct.pack('<f', a[k]) != struct.pack('<f', b[k]))
    print('%s: trace_ship vs harness_ship, %d of %d lanes differ' % (NAME, differ, n))


main()
