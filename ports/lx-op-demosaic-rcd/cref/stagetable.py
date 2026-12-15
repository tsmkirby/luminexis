"""The per-step residual table over the nine windowed captures.

`cref/stages.py` prints one tile. This runs every full tile of each capture, sums the differing
lanes per step, and prints the table `docs/tasks/P4-30-result.md` P4-43 quotes: which stage of
`rcd.c` the reconstructed-lane residual is made of.

    python cref/stagetable.py
"""

import json
import os
import struct
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = os.path.join(CRATE, 'cref')
PORT = os.path.join(CRATE, 'target', 'release', 'examples', 'trace.exe')
SHIP = os.path.join(D, 'trace_ship.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))
W = 112
VALID = 92
STAGES = ['cfa', 'vh', 'lpf', 'g', 'pcd', 'qcd', 'pq', 'r0a', 'r2a', 'r0', 'r1', 'r2']
STEP = {
    'cfa': '0     populate',
    'vh': '1.2   VH_Dir',
    'lpf': '2     low pass',
    'g': '3     green at R/B',
    'pcd': '4.0   P_CDiff_Hpf',
    'qcd': '4.0   Q_CDiff_Hpf',
    'pq': '4.1   PQ_Dir',
    'r0a': '4.2   R at B',
    'r2a': '4.2   B at R',
    'r0': '4.3   R (final)',
    'r1': '3+4.3 G (final)',
    'r2': '4.3   B (final)',
}


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def masks(filt):
    def FC(row, col):
        return (filt >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

    out = {k: [] for k in STAGES}
    out['cfa'] = [r * W + c for r in range(W) for c in range(W)]
    for row in range(4, W - 4):
        for col in range(4, W - 4):
            out['vh'].append(row * W + col)
    for row in range(2, W - 2):
        start = 2 + (FC(row, 0) & 1)
        indx = row * W + start
        for _ in range(start, W - 2, 2):
            out['lpf'].append(indx // 2)
            indx += 2
    for row in range(4, W - 4):
        start = 4 + (FC(row, 0) & 1)
        indx = row * W + start
        for _ in range(start, W - 4, 2):
            out['g'].append(indx)
            out['pq'].append(indx // 2)
            out['r0a'].append(indx)
            out['r2a'].append(indx)
            indx += 2
    for row in range(3, W - 3):
        indx = row * W + 3
        for _ in range(3, W - 3, 2):
            out['pcd'].append(indx // 2)
            out['qcd'].append(indx // 2)
            indx += 2
    for row in range(4, W - 4):
        start = 4 + (FC(row, 1) & 1)
        indx = row * W + start
        for _ in range(start, W - 4, 2):
            out['r0'].append(indx)
            out['r2'].append(indx)
            indx += 2
    for ch, key in ((0, 'r0'), (2, 'r2')):
        seeded = [r * W + c for r in range(W) for c in range(W) if FC(r, c) == ch]
        out[key] = sorted(set(seeded) | set(out['r0a' if ch == 0 else 'r2a']) | set(out[key]))
    green = [r * W + c for r in range(W) for c in range(W) if FC(r, c) == 1]
    out['r1'] = sorted(set(green) | set(out['g']))
    return out


def main():
    picks = [a for a in sys.argv[1:] if not a.startswith('--')]
    totals = {k: 0 for k in STAGES}
    lanes = {k: 0 for k in STAGES}
    for name in sorted(TABLE):
        rec = TABLE[name]
        if rec['margin'] == 0:
            continue
        if picks and not any(p in name for p in picks):
            continue
        p = os.path.join(FIX, name)
        bw, bh = rec['buffer_wh']
        filt = int(rec['filters'], 16) if isinstance(rec['filters'], str) else rec['filters']
        nv = 1 + (bh - 21) // VALID
        nh = 1 + (bw - 21) // VALID
        dirs = [os.path.join(D, 'st_ship'), os.path.join(D, 'st_port')]
        for d in dirs:
            os.makedirs(d, exist_ok=True)
        mk = masks(filt)
        sub = {k: 0 for k in STAGES}
        for tv in range(nv):
            for th in range(nh):
                if tv * VALID + W > bh or th * VALID + W > bw:
                    continue
                for exe, d in ((SHIP, dirs[0]), (PORT, dirs[1])):
                    r = subprocess.run([exe, p + '.in.f32', str(bw), str(bh), hex(filt),
                                        repr(rec['scaler']), d, str(tv), str(th)],
                                       capture_output=True)
                    if r.returncode:
                        raise SystemExit('%s: %s' % (os.path.basename(exe),
                                                     r.stderr.decode()[:200]))
                for k in STAGES:
                    a = load(os.path.join(dirs[0], k + '.f32'))
                    b = load(os.path.join(dirs[1], k + '.f32'))
                    for i in mk[k]:
                        lanes[k] += 1
                        if struct.pack('<f', a[i]) != struct.pack('<f', b[i]):
                            sub[k] += 1
        for k in STAGES:
            totals[k] += sub[k]
        print('  %-46s %s' % (name[:46], ' '.join('%s=%d' % (k, sub[k]) for k in STAGES)),
              flush=True)

    print()
    print('%-20s %10s %10s %8s' % ('step', 'differ', 'lanes', '%'))
    for k in STAGES:
        print('%-20s %10d %10d %7.2f%%'
              % (STEP[k], totals[k], lanes[k], 100.0 * totals[k] / max(lanes[k], 1)))


main()
