"""Score step 2's SLP body against its scalar tail, lane-keyed by column position.

`cref/probe/forest.py --raw --bb 111/112` is step 2's vectorised body and `--bb 119/121` its scalar
peeled iteration, and they do not pair the eight taps the same way:

```text
tail (bb 121)   near = (c[-w1] + c[+w1]) + (c[-1] + c[+1])
                far  = (c[-w1+1] + c[-w1-1]) + (c[+w1+1] + c[+w1-1])
                lpf  = ((far * 0.25) + (near * 0.5)) + c[0]

body (bb 112)   the same five sums, but each ring's four taps are paired across the ring instead
                of along it: `_1033 = _1081 + _1082` adds two *pairs of pairs*, so the two
                innermost adds are not the tail's.
```

The port writes the tail's pairing for every column. This adds the body's pairing for the columns
the vector body covers - `4 * ((tile_cols - 11) / 4 + 1)` of them, the same split `hp7_h_body_cols`
uses and `cref/probe/lanephase.py` confirmed for `rcd.c:205` - and scores it.

The body's pair identity is not readable from the dump without resolving four hoisted cursors, so
every pairing of each ring is tried and scored; the table is the evidence either way.

    python cref/probe/step2key.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """    for row in 2..tile_rows.saturating_sub(2) {
        let start = 2 + (fc(filters, row as i64, 0) & 1);
        let mut indx = row * TILESIZE + start;
        let mut lp = indx / 2;
        for _ in (start..tile_cols.saturating_sub(2)).step_by(2) {"""

# The four far taps and four near taps of one column, in the source's own order.
FAR = ('- W1 - 1', '- W1 + 1', '+ W1 - 1', '+ W1 + 1')
NEAR = ('- W1', '+ W1', '- 1', '+ 1')

FAR_PAIRS = {
    'rows': ((0, 1), (2, 3)),
    'cols': ((0, 2), (1, 3)),
    'diag': ((0, 3), (1, 2)),
}
NEAR_PAIRS = {
    'cards': ((0, 1), (2, 3)),
    'diag1': ((0, 2), (1, 3)),
    'diag2': ((0, 3), (1, 2)),
}


def body(fk, nk):
    def ring(taps, pairs, scale):
        (a, b), (c, d) = pairs
        lo = 's.cfa[indx %s] + s.cfa[indx %s]' % (taps[a], taps[b])
        hi = 's.cfa[indx %s] + s.cfa[indx %s]' % (taps[c], taps[d])
        return '(%s) * %s' % (('(%s + %s)' % (lo, hi)), scale)

    far = ring(FAR, FAR_PAIRS[fk], '0.25')
    near = ring(NEAR, NEAR_PAIRS[nk], '0.5')
    return """    for row in 2..tile_rows.saturating_sub(2) {
        let start = 2 + (fc(filters, row as i64, 0) & 1);
        let body_cols = hp7_h_body_cols(tile_cols);
        let mut indx = row * TILESIZE + start;
        let mut lp = indx / 2;
        let mut off = 0usize;
        for _ in (start..tile_cols.saturating_sub(2)).step_by(2) {
            if off < body_cols {
                // The SLP body: each ring's taps paired across the ring (forest.py --bb 112).
                let far = %s;
                let near = %s;
                s.pq[lp] = (far + near) + s.cfa[indx];
                off += 1;
                indx += 2;
                lp += 1;
                continue;
            }
            off += 1;""" % (far, near)


def gate():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def main():
    original = open(SRC, encoding='utf-8').read()
    if CURRENT not in original:
        raise SystemExit('step 2 loop not found - the port changed shape')
    backup = SRC + '.s2key'
    shutil.copyfile(SRC, backup)
    results = []
    try:
        base = gate()
        print('baseline %d' % base, flush=True)
        for fk in FAR_PAIRS:
            for nk in NEAR_PAIRS:
                new = original.replace(CURRENT, body(fk, nk), 1)
                open(SRC, 'w', encoding='utf-8').write(new)
                got = gate()
                open(SRC, 'w', encoding='utf-8').write(original)
                if got is None:
                    print('far=%-5s near=%-6s build failed' % (fk, nk), flush=True)
                    continue
                results.append((got, fk, nk))
                print('far=%-5s near=%-6s %8d  (%+d)' % (fk, nk, got, got - base), flush=True)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
    results.sort()
    print()
    for got, fk, nk in results[:3]:
        print('%8d  far=%s near=%s' % (got, fk, nk))


main()
