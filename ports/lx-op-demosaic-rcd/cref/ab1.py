"""Score one candidate edit of `rcd.rs` against the shipped oracle, with the gate's own count.

`docs/PORTING.md` forbids guessing gcc's grouping, so every candidate is measured: the script
writes the edit, runs `oracle_pixels::reconstructed_lanes_match_the_capture` (the gate P4-43 is
about, tolerance 0 against the shipped object), prints the count, and restores the file.

    python cref/ab1.py <old> <new>            # one edit, as literal text
    python cref/ab1.py --file edits.py        # a file defining CANDIDATES = [(label, old, new)]

The count is printed with its delta from the current file, and the file is always restored.
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')


def gate():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
        if 'error[' in line or 'error:' in line:
            return None
    return None


def run(label, old, new, original, base):
    if old not in original:
        print('%-56s PATTERN ABSENT' % label)
        return base
    open(SRC, 'w', encoding='utf-8').write(original.replace(old, new, 1))
    got = gate()
    if got is None:
        print('%-56s build failed' % label)
        open(SRC, 'w', encoding='utf-8').write(original)
        return base
    print('%-56s %8d  (%+d)' % (label, got, got - base), flush=True)
    open(SRC, 'w', encoding='utf-8').write(original)
    return got


def main():
    original = open(SRC, encoding='utf-8').read()
    backup = SRC + '.ab1'
    shutil.copyfile(SRC, backup)
    try:
        base = gate()
        print('baseline %s' % base, flush=True)
        if sys.argv[1] == '--file':
            ns = {}
            exec(open(sys.argv[2], encoding='utf-8').read(), ns)
            for label, old, new in ns['CANDIDATES']:
                run(label, old, new, original, base)
        else:
            run('candidate', sys.argv[1], sys.argv[2], original, base)
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)


main()
