"""How much of the hot loops' time is index bounds checking?

The crate is `#![forbid(unsafe_code)]`, so every plane access is a checked index. LLVM elides most
of those checks when it can prove the range, but these loops address eight planes through a
runtime-colour selector and taps at `indx ± 3*W3`, which is exactly the shape where it cannot.

This measures the ceiling: the two diagonal steps are rebuilt with `get_unchecked`, and the delta
is the cost of the checks. The variant is a *measurement*, never a candidate - `forbid(unsafe_code)`
stays.

    python cref/bounds51.py [runs]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RCD = os.path.join(CRATE, 'src', 'rcd.rs')
LIB = os.path.join(CRATE, 'src', 'lib.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\\.cargo\\bin\\cargo.exe')

# Step 4.2's eight opposite-colour taps through `plane(c)`, and 4.3's four per channel.
P42_OLD = """            let (nw_c, ne_c, sw_c, se_c) = (
                s.plane(c)[d_nw],
                s.plane(c)[d_ne],
                s.plane(c)[d_sw],
                s.plane(c)[d_se],
            );
            let (far_nw, far_ne, far_sw, far_se) = (
                s.plane(c)[indx - W3 - 3],
                s.plane(c)[indx - W3 + 3],
                s.plane(c)[indx + W3 - 3],
                s.plane(c)[indx + W3 + 3],
            );"""

P42_NEW = """            let pc = s.plane(c);
            let g_ = |i: usize| unsafe { *pc.get_unchecked(i) };
            let (nw_c, ne_c, sw_c, se_c) = (g_(d_nw), g_(d_ne), g_(d_sw), g_(d_se));
            let (far_nw, far_ne, far_sw, far_se) = (
                g_(indx - W3 - 3),
                g_(indx - W3 + 3),
                g_(indx + W3 - 3),
                g_(indx + W3 + 3),
            );"""

P43_OLD = """                let (n_c, s_c, w_c, e_c) =
                    (s.plane(ch)[dn], s.plane(ch)[ds], s.plane(ch)[dw], s.plane(ch)[de]);
                let (far_n, far_s, far_w, far_e) = (
                    s.plane(ch)[indx - W3],
                    s.plane(ch)[indx + W3],
                    s.plane(ch)[indx - 3],
                    s.plane(ch)[indx + 3],
                );"""

P43_NEW = """                let pch = s.plane(ch);
                let g_ = |i: usize| unsafe { *pch.get_unchecked(i) };
                let (n_c, s_c, w_c, e_c) = (g_(dn), g_(ds), g_(dw), g_(de));
                let (far_n, far_s, far_w, far_e) =
                    (g_(indx - W3), g_(indx + W3), g_(indx - 3), g_(indx + 3));"""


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


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 2
    original = open(RCD, encoding='utf-8').read()
    if P42_OLD not in original or P43_OLD not in original:
        raise SystemExit('the two steps have changed; update cref/bounds51.py')
    unchecked = original.replace(P42_OLD, P42_NEW, 1).replace(P43_OLD, P43_NEW, 1)
    # `forbid(unsafe_code)` is a crate-level attribute in `lib.rs`; it becomes `allow` for the
    # measurement only.
    lib = open(LIB, encoding='utf-8').read()
    if '#![forbid(unsafe_code)]' not in lib:
        raise SystemExit('lib.rs no longer forbids unsafe; update cref/bounds51.py')
    backup = RCD + '.bounds51'
    lib_backup = LIB + '.bounds51'
    shutil.copyfile(RCD, backup)
    shutil.copyfile(LIB, lib_backup)
    try:
        acc = {'checked': {}, 'unchecked': {}}
        for _ in range(runs):
            for label, src, libsrc in ((('checked'), original, lib), ('unchecked', unchecked,
                                             lib.replace('#![forbid(unsafe_code)]', '#![allow(unsafe_code)]'))):
                open(RCD, 'w', encoding='utf-8').write(src)
                open(LIB, 'w', encoding='utf-8').write(libsrc)
                for k, v in bench().items():
                    acc[label].setdefault(k, []).append(v)
        for label in ('checked', 'unchecked'):
            print('%-10s %s' % (label, '  '.join(
                '%s %6.1f ms' % (k, sum(v) / len(v)) for k, v in sorted(acc[label].items()))), flush=True)
        base = {k: sum(v) / len(v) for k, v in acc['checked'].items()}
        new = {k: sum(v) / len(v) for k, v in acc['unchecked'].items()}
        print('delta      %s' % '  '.join('%s %+6.1f ms' % (k, new[k] - base[k]) for k in sorted(base)))
    finally:
        shutil.copyfile(backup, RCD)
        shutil.copyfile(lib_backup, LIB)
        os.unlink(backup)
        os.unlink(lib_backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
