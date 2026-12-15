"""Where the full-frame time goes, one stage at a time, in both thread modes.

P4-51 asks for the gap to darktable's 43 ms to be closed without changing a bit, so the first
question is which code costs the time. This driver removes one stage of `run_tile` at a time (the
loops disappear and later stages then read stale scratch - the values change, the cost structure
does not) and times the same workload, so each row is an upper bound on that stage's share.

The PPG pre-pass and the write-back are measured the same way.

    python cref/stagecost51.py [runs]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RCD = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\\.cargo\\bin\\cargo.exe')

# A span: everything from `start` up to (not including) `end` is replaced by a comment, so the
# stage's loops are gone and the trace hook that follows them stays.
SPANS = [
    ('step 0 populate', '    // ---- Step 0: populate', '    trace.cfa(&s.cfa);'),
    ('step 1.1 vert hpf', '    // Step 1.1 (rcd.c:184-191)', '    // Step 1.2 (rcd.c:194-219)'),
    ('step 1.2 VH_Dir', '    // Step 1.2 (rcd.c:194-219)', '    trace.vh(&s.vh);'),
    ('step 2 low pass', '    // ---- STEP 2: the low pass', '    trace.lpf(&s.pq);'),
    ('step 3 green at R/B', '    // ---- Step 3: green at red and blue', '    trace.g(&s.r1);'),
    ('step 4.0 P/Q hpf', '    // ---- Step 4.0:', '    trace.pq0(&s.p_cd, &s.q_cd);'),
    ('step 4.1 PQ_Dir', '    // ---- Step 4.1:', '    trace.pq1(&s.pq);'),
    ('step 4.2 R/B at R/B', '    // ---- Step 4.2:', '    trace.rb(&s.r0, &s.r2);'),
    ('step 4.3 R/B at G', '    // ---- Step 4.3:', '    trace.rgb(&s.r0, &s.r1, &s.r2);'),
]

# A rewrite: the write-back's three stores per pixel become one, so the row still walks the same
# addresses but writes a quarter of the bytes.
WRITE_BACK = (
    """            band[o_idx] = scaler * s.r0[idx].max(0.0);
            band[o_idx + 1] = scaler * s.r1[idx].max(0.0);
            band[o_idx + 2] = scaler * s.r2[idx].max(0.0);
            band[o_idx + 3] = 0.0;""",
    """            band[o_idx] = scaler * s.r0[idx].max(0.0);""",
)

PPG_CALL = '    demosaic_ppg(out, input, width, height, filters, 0.0, BORDER as i32);\n'


def bench():
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    out = {}
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'(LX_THREADS=\d)\s+RCD.*p50 ([\d.]+) ms', line)
        if m:
            out[m.group(1)] = float(m.group(2))
    if not out:
        raise SystemExit((p.stdout + p.stderr)[-3000:])
    return out


def strip_span(src, start, end):
    a = src.find(start)
    if a < 0:
        return None, 'start marker absent'
    b = src.find(end, a)
    if b < 0 or b == a:
        return None, 'end marker absent'
    return src[:a] + '    // stage removed for cref/stagecost51.py\n' + src[b:], None


def report(label, base, got):
    cells = '  '.join('%s %6.1f ms (%+5.1f)' % (k, got[k], got[k] - base[k]) for k in sorted(got))
    print('%-22s %s' % (label, cells), flush=True)


def run_variant(original, base, label, patched):
    if patched is None or patched == original:
        print('%-22s SKIPPED: %s' % (label, 'pattern absent'))
        return
    open(RCD, 'w', encoding='utf-8').write(patched)
    try:
        report(label, base, bench())
    finally:
        open(RCD, 'w', encoding='utf-8').write(original)


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    original = open(RCD, encoding='utf-8').read()
    backup = RCD + '.stagecost51'
    shutil.copyfile(RCD, backup)
    try:
        base = {}
        for i in range(runs):
            b = bench()
            if not base:
                base = b
            report('as written (%d)' % i, base, b)
        for label, start, end in SPANS:
            patched, why = strip_span(original, start, end)
            if patched is None:
                print('%-22s SKIPPED: %s' % (label, why))
                continue
            run_variant(original, base, label, patched)
        find, repl = WRITE_BACK
        run_variant(original, base, 'write-back (1 of 3 lanes)',
                    original.replace(find, repl, 1) if find in original else None)
        run_variant(original, base, 'PPG pre-pass', original.replace(PPG_CALL, '', 1))
    finally:
        shutil.copyfile(backup, RCD)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
