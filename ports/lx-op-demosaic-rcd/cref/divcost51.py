"""What do the exact divisions cost, and what would a cheaper stand-in buy?

RCD's ratio statements that the shipped build computes with `rcpss` are already transcribed
(`div_rcp`). Every *other* ratio is a true `divss` in the shipped object, so the port must keep an
exact IEEE division - but the question this measures is how much of the pooled time those divisions
occupy. Each variant replaces the body of `rcd::div` with a cheaper operation that has the same
operand traffic and the same register pressure, so the delta is the division's share.

Variants are *measurements only* - none of them is a candidate, because all of them change bits.

    python cref/divcost51.py [runs]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RCD = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\\.cargo\\bin\\cargo.exe')

BODY = """pub(crate) fn div(a: f32, b: f32) -> f32 {
    #[cfg(feature = "recip")]
    {
        a * (1.0f32 / b)
    }
    #[cfg(not(feature = "recip"))]
    {
        a / b
    }
}"""

VARIANTS = [
    ('as written', BODY),
    ('a * b', BODY.replace('        a / b\n', '        a * b\n')),
    ('a * (1/b)', BODY.replace('        a / b\n', '        a * (1.0f32 / b)\n')),
    ('b', BODY.replace('        a / b\n', '        b + a\n')),
]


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
    if BODY not in original:
        raise SystemExit('div() body has changed; update cref/divcost51.py')
    backup = RCD + '.divcost51'
    shutil.copyfile(RCD, backup)
    try:
        acc = {label: {} for label, _ in VARIANTS}
        for _ in range(runs):
            for label, body in VARIANTS:
                open(RCD, 'w', encoding='utf-8').write(original.replace(BODY, body, 1))
                for k, v in bench().items():
                    acc[label].setdefault(k, []).append(v)
        for label, _ in VARIANTS:
            print('%-12s %s' % (label, '  '.join(
                '%s %6.1f ms' % (k, sum(v) / len(v)) for k, v in sorted(acc[label].items()))), flush=True)
    finally:
        shutil.copyfile(backup, RCD)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
