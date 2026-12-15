"""Produce `tests/cref-ieee.json`: a SHA-256 of the reference C source's output for every
fixture the port serves.

The reference is `cref/harness.c`, which includes darktable 5.6.2's own
`iop/demosaicing/{basics,ppg,rcd}.c` unchanged, compiled with `-O3 -fno-fast-math` so the
source's expressions are evaluated in the source's order. That build is the parity target: the
port must reproduce it bit for bit.

`cref/served.txt` lists the fixtures `lx-op-demosaic-rcd::process` serves; the rest commit a
method the port reports as `NotPorted`, so there is nothing to compare.
"""

import hashlib
import json
import os
import re
import subprocess

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\cref'
REF = os.path.join(D, 'harness_ieee.exe')
OUT = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\tests\cref-ieee.json'
SERVED = os.path.join(D, 'served.txt')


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
