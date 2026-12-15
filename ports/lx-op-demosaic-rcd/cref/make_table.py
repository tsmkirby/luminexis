"""Produce `tests/cref-ship.json`: a SHA-256 of the *shipped* build's output per fixture.

The reference is no longer a rebuild of darktable's sources at flags we choose. It is the
shipped object itself: `cref/build_shipped.py` globalizes `rcd_demosaic` and `demosaic_ppg` in
`build/lib/darktable/plugins/CMakeFiles/demosaic.dir/introspection_demosaic.c.obj` and links a
driver straight against those bytes. P4-37 §1 established that object's `.text` is byte-identical
to a rebuild from `build_real_tu.cmd`, so these are the functions darktable 5.6.2 runs.

That is the point of P4-42: `docs/PORTING.md`'s "The shipped object is the oracle". A digest
generated from `-fno-fast-math` was a gate against a build that never ships, and it is what made
the two gate-2 assertions pin opposite arithmetics (P4-39 §4).

`cref/served.txt` lists the fixtures `lx-op-demosaic-rcd::process` serves. The table covers the
methods this driver can call - RCD (5) and PPG (0). The two passthrough methods are inlined into
`process` in the shipped object and have no symbol to call; those two captures are covered by
`the_passthrough_methods_are_exact_copies`, which needs no table because the method is a copy.

    python cref/build_shipped.py     # writes cref/shipped.exe
    python cref/make_table.py        # rewrites tests/cref-ship.json
"""

import hashlib
import json
import os
import re
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\cref'
REF = os.path.join(D, 'shipped.exe')
OUT = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\tests\cref-ship.json'
SERVED = os.path.join(D, 'served.txt')

# The methods `cref/shipped.exe` can dispatch to. `process` inlines the passthroughs, so they
# have no symbol in the shipped object to call; their oracle is the capture itself.
CALLABLE = (0, 5)


def meta(p):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p).read()))


def main():
    served = [l.strip() for l in open(SERVED) if l.strip()]
    rows = {}
    for name in served:
        p = os.path.join(FIX, name + '.json')
        j = meta(p)
        in_path = p[:-5] + '.in.f32'
        if 'window' in j:
            m = int(j.get('in_margin', 0))
            w = j['window']['w'] + 2 * m
            h = j['window']['h'] + 2 * m
            out_wh = [j['window']['w'], j['window']['h']]
            margin = m
        else:
            w, h = j['input']['width'], j['input']['height']
            out_wh = [w, h]
            margin = 0
        pm = [x['v'] for x in j['input']['processed_maximum']]
        scaler = max(1.0, max(pm[:3]))
        filt = j['input']['filters']
        filt = int(filt, 16) if isinstance(filt, str) else filt
        # The method `commit_params` stored: byte offset 8 of the 152-byte committed blob.
        hexs = j['commit_data_hex']
        committed = int.from_bytes(bytes.fromhex(hexs[16:24]), 'little', signed=True)
        meth = committed & ~2048
        if meth not in CALLABLE:
            print('%-62s method %d: not callable in the shipped object' % (name[:62], meth))
            continue
        tmp = os.path.join(D, 'ref_tmp.f32')
        try:
            r = subprocess.run(
                [REF, in_path, str(w), str(h), hex(filt), repr(scaler), tmp, str(meth)],
                capture_output=True, timeout=180,
            )
        except subprocess.TimeoutExpired:
            print('%-62s reference did not terminate' % name[:62])
            continue
        if r.returncode != 0:
            print('%-62s reference refused: %s' % (name[:62], r.stderr.decode()[:70]))
            continue
        blob = open(tmp, 'rb').read()
        os.unlink(tmp)
        rows[name] = {
            'sha256': hashlib.sha256(blob).hexdigest(),
            'buffer_wh': [w, h],
            'output_wh': out_wh,
            'margin': margin,
            'filters': hex(filt),
            'scaler': scaler,
            'committed_method': committed,
            'method': meth,
            'lanes': len(blob) // 4,
        }
        print('%-62s %s' % (name[:62], rows[name]['sha256'][:16]))
    with open(OUT, 'w') as fh:
        json.dump(rows, fh, indent=1, sort_keys=True)
    print('wrote', OUT, len(rows), 'entries')


main()
