"""Compare the port's `dump` example against `tests/cref-ship.json`.

This is `every_served_fixture_matches_the_reference_source` outside the test harness, per
fixture, with the differing-lane count for the ones that fail - so a near miss and a real
divergence are told apart.

    cargo build --release --example dump
    python cref/parity.py
"""

import hashlib
import json
import os
import struct
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RUST = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
TABLE = os.path.join(CRATE, 'tests', 'cref-ship.json')


def f32s(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def ulp(a, b):
    ia = struct.unpack('<i', struct.pack('<f', a))[0]
    ib = struct.unpack('<i', struct.pack('<f', b))[0]
    return abs(ia - ib)


def main():
    table = json.load(open(TABLE))
    match = 0
    near = 0
    bad = 0
    worst_total = 0
    for name, rec in sorted(table.items()):
        p = os.path.join(FIX, name)
        w, h = rec['buffer_wh']
        tmp = os.path.join(CRATE, 'cref', 'parity_tmp.f32')
        r = subprocess.run(
            [RUST, p + '.in.f32', str(w), str(h), rec['filters'], repr(rec['scaler']), tmp,
             str(rec['method'])],
            capture_output=True,
        )
        if r.returncode:
            print('%-58s RUST FAILED %s' % (name[:58], r.stderr.decode()[:70]))
            bad += 1
            continue
        blob = open(tmp, 'rb').read()
        os.unlink(tmp)
        got_sha = hashlib.sha256(blob).hexdigest()
        if got_sha == rec['sha256']:
            match += 1
            continue
        # Not equal: how many lanes, and by how much?
        want_path = os.path.join(CRATE, 'cref', 'parity_want.f32')
        subprocess.run([os.path.join(CRATE, 'cref', 'shipped.exe'), p + '.in.f32', str(w),
                        str(h), rec['filters'], repr(rec['scaler']), want_path,
                        str(rec['method'])], check=True, capture_output=True)
        got = f32s_blob(blob)
        want = f32s(want_path)
        os.unlink(want_path)
        lanes = min(len(got), len(want))
        d = mx = 0
        for k in range(lanes):
            if got[k] == want[k]:
                continue
            d += 1
            mx = max(mx, ulp(got[k], want[k]))
        worst_total += d
        pct = 100.0 * d / lanes
        print('%-58s %8d/%-8d %5.2f%%  max %6d ulp' % (name[:58], d, lanes, pct, mx))
        if pct < 5.0:
            near += 1
        else:
            bad += 1
    print()
    print('bit identical: %d of %d   (near misses <5%%: %d, far: %d, lanes off overall: %d)'
          % (match, len(table), near, bad, worst_total))


def f32s_blob(blob):
    return struct.unpack('<%df' % (len(blob) // 4), blob)


main()
