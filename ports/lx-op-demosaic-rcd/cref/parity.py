"""Compare the port's `dump` example against `tests/cref-ieee.json`.

Build first, from the crate root:

    cargo build --release --example dump
    python cref/parity.py
"""

import hashlib
import json
import os
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RUST = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
TABLE = os.path.join(CRATE, 'tests', 'cref-ieee.json')


def main():
    table = json.load(open(TABLE))
    match = differ = 0
    for name, rec in sorted(table.items()):
        p = os.path.join(FIX, name)
        w, h = rec['buffer_wh']
        tmp = os.path.join(CRATE, 'cref', 'parity_tmp.f32')
        r = subprocess.run(
            [RUST, p + '.in.f32', str(w), str(h), rec['filters'], repr(rec['scaler']), tmp, str(rec['method'])],
            capture_output=True,
        )
        if r.returncode:
            print('%-62s RUST FAILED %s' % (name[:62], r.stderr.decode()[:90]))
            continue
        got = hashlib.sha256(open(tmp, 'rb').read()).hexdigest()
        os.unlink(tmp)
        if got == rec['sha256']:
            match += 1
        else:
            differ += 1
            print('%-62s DIFFERS  C %s  Rust %s' % (name[:62], rec['sha256'][:16], got[:16]))
    print('bit-identical to the reference C source: %d of %d' % (match, match + differ))


main()
