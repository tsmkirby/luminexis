"""What does the `rcpss` transcription cost at the two ratio call sites? A/B, same session.

The model costs a table read plus a handful of integer operations where a `divss` used to be, and
one `divss` was replaced by a division inside the model - so the question is whether it is actually
more work. This measures the same crate twice, with `div_rcp` mapped to `div` and with it as
written, alternating the two so a drifting machine cannot fake a difference.

    python cref/rcpcost.py [rounds]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

BODY = """    debug_assert!(b > 0.0 && b.is_finite());
    let r = crate::rcp_table::rcpss_pos(b);
    a * crate::rcp_table::newton(b, r)
}"""
PLAIN = """    a / b
}"""


def bench(label):
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    got = {}
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'(LX_THREADS=\d)\s+RCD.*p50 ([\d.]+) ms', line)
        if m:
            got[m.group(1)] = float(m.group(2))
    print('  %-12s %s' % (label, '  '.join('%s %.1f' % (k, v) for k, v in sorted(got.items()))),
          flush=True)
    return got


def main():
    rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    original = open(SRC, encoding='utf-8').read()
    if BODY not in original:
        raise SystemExit('div_rcp body not found - the port changed shape')
    plain = original.replace(BODY, PLAIN, 1)
    backup = SRC + '.rcpcost'
    shutil.copyfile(SRC, backup)
    pairs = []
    try:
        for i in range(rounds):
            open(SRC, 'w', encoding='utf-8').write(original)
            a = bench('rcpss (%d)' % i)
            open(SRC, 'w', encoding='utf-8').write(plain)
            b = bench('div (%d)' % i)
            pairs.append((a.get('LX_THREADS=0'), b.get('LX_THREADS=0')))
        print()
        for x, y in pairs:
            if x and y:
                print('  pooled: rcpss %.1f ms, div %.1f ms, delta %+.1f ms (%+.1f%%)'
                      % (x, y, x - y, 100.0 * (x - y) / y))
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
