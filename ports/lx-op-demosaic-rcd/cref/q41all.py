"""Can any standalone build of step 4.1 reproduce the shipped `PQ_Dir`?

The question P4-43's remaining 41 %-of-`PQ_Dir` residual turns on. Inputs are the shipped build's
own `P_CDiff_Hpf`/`Q_CDiff_Hpf`, which `cref/stagetable.py` shows are bit-exact on every lane of
every capture, so this isolates the one statement.

Three candidates, each built from the *same* source text:

- the source expression at `-O2`, where nothing is reassociated (`q41.c`, plain);
- the source expression with `build.ninja`'s flags (`q41.c`);
- every permutation and association of the two three-term sums at `-O2` (`q41perm.c`).

`q41perm.c` exists because `-ffast-math` reassociates: the shipped GIMPLE prints
`Q_Stat = Q[indx4] + (Q[indx2] + Q[indx3+1])`, whose operands are a permutation of the source's.

Each fixture is traced into a **fresh** directory. An earlier run of this measurement reused a
directory another probe had written and reported 0 differing lanes, which was a stale plane and
not a result; `cref/q41flags.py` is the ablation that caught it.

    python cref/q41all.py
"""

import json
import os
import re
import shutil
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
Q41 = os.path.join(D, 'probe', 'q41.c')
PERM = os.path.join(D, 'probe', 'q41perm.c')
OUT = os.path.join(D, 'q41all')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
SHIP_FLAGS = ['-O3', '-DNDEBUG', '-ffast-math', '-fno-finite-math-only',
              '-fexpensive-optimizations', '-std=c99']


def meta(path):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(path).read()))


def build():
    os.environ['PATH'] = r'C:\msys64\ucrt64\bin;' + os.environ.get('PATH', '')
    os.makedirs(OUT, exist_ok=True)
    plain = os.path.join(OUT, 'q41_plain.exe')
    ship = os.path.join(OUT, 'q41_ship.exe')
    perm = os.path.join(OUT, 'q41_perm.exe')
    for exe, flags, src in ((plain, ['-O2', '-std=c99'], Q41),
                            (ship, SHIP_FLAGS, Q41),
                            (perm, ['-O2', '-std=c99'], PERM)):
        r = subprocess.run([GCC] + flags + ['-o', exe, src], capture_output=True, text=True)
        if r.returncode:
            raise SystemExit('build failed for %s:\n%s' % (os.path.basename(exe), r.stderr[-1500:]))
    return plain, ship, perm


def main():
    plain, ship, perm = build()
    print('%-46s %8s %8s %8s' % ('fixture', 'plain', 'shipped', 'best perm'))
    tot = {'plain': 0, 'ship': 0, 'perm': 0, 'lanes': 0}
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
        vals = struct.unpack('<%df' % (os.path.getsize(p + '.in.f32') // 4),
                             open(p + '.in.f32', 'rb').read())
        if pad_r or pad_c:
            nw, nh = bw + pad_c, bh + pad_r
            out = [0.0] * (nw * nh)
            for r in range(nh):
                sr = max(0, min(bh - 1, r - pad_r))
                for c in range(nw):
                    sc = max(0, min(bw - 1, c - pad_c))
                    out[r * nw + c] = vals[sr * bw + sc]
            inp = os.path.join(OUT, 'in.f32')
            with open(inp, 'wb') as fh:
                fh.write(struct.pack('<%df' % len(out), *out))
        else:
            inp, nw, nh = p + '.in.f32', bw, bh

        # A directory per fixture, emptied first: no plane can be left over from another run.
        td = os.path.join(OUT, 'trace')
        if os.path.isdir(td):
            shutil.rmtree(td)
        os.makedirs(td)
        r = subprocess.run([os.path.join(D, 'trace_ship.exe'), inp, str(nw), str(nh),
                            hex(filt), repr(rec['scaler']), td, '0', '0'], capture_output=True)
        if r.returncode:
            print('%-46s trace failed' % name[:46])
            continue

        def run(exe):
            o = subprocess.run([exe, td, hex(filt), '112', '112'], capture_output=True, text=True)
            return o.stdout

        a = run(plain)
        b = run(ship)
        c = run(perm)
        m = re.search(r': (\d+) of (\d+) differ', a)
        n = re.search(r': (\d+) of (\d+) differ', b)
        k = re.search(r'best any combination: (\d+) of (\d+)', c)
        if not (m and n and k):
            print('%-46s unparsed' % name[:46])
            continue
        lanes = int(m.group(2))
        dplain, dship, best = int(m.group(1)), int(n.group(1)), lanes - int(k.group(1))
        tot['plain'] += dplain
        tot['ship'] += dship
        tot['perm'] += best
        tot['lanes'] += lanes
        print('%-46s %8d %8d %8d  of %d' % (name[:46], dplain, dship, best, lanes))
    print('%-46s %8d %8d %8d  of %d'
          % ('TOTAL', tot['plain'], tot['ship'], tot['perm'], tot['lanes']))


main()
