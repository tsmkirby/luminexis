"""Does the generic `Sink` parameter cost pooled time, beyond the hooks themselves?

`cref/hookcost.py` deleted the hook statements and the pooled p50 did not move, but that variant
still had `run_tile<T: Sink>`. This produces a variant with **no** trace parameter at all - the
function as it was before P4-43's tracing - and benchmarks the two against each other, so the
question "does instrumenting cost speed" is answered separately from "is the machine busy".

    python cref/genericcost.py [runs]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\\cargo.exe')

HOOK = re.compile(r'^    trace\.(?:cfa|vh|lpf|g|pq0|pq1|rb|rgb)\(.*\);\n', re.M)


def bench(label):
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    out = []
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'(LX_THREADS=\d)\s+RCD.*p50 ([\d.]+) ms', line)
        if m:
            out.append((m.group(1), float(m.group(2))))
    print('  %-22s %s' % (label, '  '.join('%s %.1f ms' % t for t in out)), flush=True)


def strip_all(text):
    """The port as it was before tracing: no type parameter, no parameter, no hooks."""
    text = HOOK.sub('', text)
    text = text.replace('fn run_tile<T: Sink>(', 'fn run_tile(')
    text = text.replace('    mut trace: T,\n', '')
    text = text.replace('            num_horizontal, NoTrace,\n', '            num_horizontal,\n')
    # `trace_one_tile` still wants a dump; it gets an empty one, which is enough for timing.
    text = text.replace("""        num_horizontal,
        &mut dump,
    );
    dump""", """        num_horizontal,
    );
    dump""")
    return text


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    original = open(SRC, encoding='utf-8').read()
    plain = strip_all(original)
    backup = SRC + '.genericcost'
    shutil.copyfile(SRC, backup)
    try:
        for i in range(runs):
            bench('instrumented (%d)' % i)
        open(SRC, 'w', encoding='utf-8').write(plain)
        p = subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE,
                           capture_output=True, text=True)
        if p.returncode:
            raise SystemExit('plain variant did not build:\n' + (p.stdout + p.stderr)[-2000:])
        for i in range(runs):
            bench('plain (%d)' % i)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
