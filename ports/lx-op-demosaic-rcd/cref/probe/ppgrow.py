"""Per-row and per-column PPG residuals at `margin = 10`, against the row split gcc made.

`-fdump-tree-optimized` shows `demosaic_ppg._omp_fn.0` with **two** copies of pass 2's loop body,
split by `bb 5`'s test `j_36 < height - border`: the first copy (`bb 13..19`) is taken when the row
can still hit the `i == border` jump, the second (`bb 25..31`) when it cannot. They are separate SSA
regions, so gcc grouped their named intermediates independently - and it did:

```text
copy A (bb 19)   guessy = pyM + (pym + pc)        <- centre inside
                 diffx  = _204*3 + _198*2,  _204 = |pxm-pxM| + (|pxM2-pc| + |pxm2-pc|)
copy B (bb 31)   guessy = pc + (pym + pyM)        <- row taps inside
                 diffx  = _114*3 + _120*2,  _114 = (|pxm2-pc| + |pxM2-pc|) + |pxm-pxM|
```

This prints the residual's row histogram so the split can be read off the data rather than assumed.

    python cref/probe/ppgrow.py <fixture> [margin]
"""

import json
import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'ppgonly.exe')
SHIP = os.path.join(D, 'ppg_shipped.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    name = sys.argv[1]
    margin = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    rec = TABLE[name]
    p = os.path.join(FIX, name)
    bw, bh = rec['buffer_wh']
    border = margin + 3
    a_p = os.path.join(D, 'ppgrow_port.f32')
    b_p = os.path.join(D, 'ppgrow_ship.f32')
    args = [p + '.in.f32', str(bw), str(bh), rec['filters'], repr(rec['scaler'])]
    subprocess.run([PORT] + args + [a_p, str(margin)], check=True, capture_output=True)
    subprocess.run([SHIP] + args + [b_p, str(margin)], check=True, capture_output=True)
    got = f32s(a_p)
    want = f32s(b_p)
    os.unlink(a_p)
    os.unlink(b_p)

    rows = {}
    cols = {}
    for k in range(min(len(got), len(want))):
        if struct.pack('<f', got[k]) == struct.pack('<f', want[k]):
            continue
        px, _lane = divmod(k, 4)
        row, col = divmod(px, bw)
        rows[row] = rows.get(row, 0) + 1
        cols[col] = cols.get(col, 0) + 1

    print('%s %dx%d margin %d border %d' % (name, bw, bh, margin, border))
    print('  gcc split: copy A for j < %d, copy B for j >= %d'
          % (bh - border, bh - border))
    lo = [r for r in rows if r < bh - border]
    hi = [r for r in rows if r >= bh - border]
    print('  rows with a difference below the split: %d rows, %d lanes (%s..%s)'
          % (len(lo), sum(rows[r] for r in lo), min(lo) if lo else '-', max(lo) if lo else '-'))
    print('  rows with a difference at or above it:  %d rows, %d lanes (%s..%s)'
          % (len(hi), sum(rows[r] for r in hi), min(hi) if hi else '-', max(hi) if hi else '-'))
    top = sorted(rows.items(), key=lambda kv: -kv[1])[:12]
    print('  busiest rows: %s' % ', '.join('%d:%d' % kv for kv in top))
    topc = sorted(cols.items(), key=lambda kv: -kv[1])[:12]
    print('  busiest cols: %s' % ', '.join('%d:%d' % kv for kv in topc))
    print('  cols with a difference: %d, range %d..%d (image 0..%d)'
          % (len(cols), min(cols), max(cols), bw - 1))
    print('  lanes at col >= width - border (the jump region): %d of %d'
          % (sum(v for c, v in cols.items() if c >= bw - border), sum(cols.values())))


main()
