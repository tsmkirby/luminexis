"""Per-source-line instruction census of `rcd_demosaic._omp_fn.0` in the shipped object.

`cref/real_tu.obj` is `introspection_demosaic.c` compiled with the exact command
`build.ninja` records, whose `.text` is byte identical to the shipped plugin's (P4-37 §1).
`lines.py` reads the DLL's separate `.dbg`; this reads our own object, which is the same
lowering and is the specification for the transcription.

    python cref/census.py [obj] [symbol]
"""

import collections
import os
import re
import subprocess
import sys

OBJDUMP = r'C:\msys64\ucrt64\bin\objdump.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'

FILE_RE = re.compile(r'(\S+\.(?:c|h|cc)):\s*$')
ROW_RE = re.compile(r'^\s*(\S+\.(?:c|h|cc))\s+(\d+)\s+0x([0-9a-f]+)')
CONT_RE = re.compile(r'^\s*(\d+)\s+0x([0-9a-f]+)')


def run(args):
    return subprocess.run(args, capture_output=True, text=True, errors='replace').stdout


def symbols(path):
    """FUNC symbols, made absolute against the .text VMA."""
    base = 0
    for l in run([OBJDUMP, '-h', path]).splitlines():
        m = re.match(r'^\s*\d+\s+\.text\s+([0-9a-f]+)\s+([0-9a-f]+)', l)
        if m:
            base = int(m.group(2), 16)
    syms = {}
    for l in run([OBJDUMP, '-t', path]).splitlines():
        if '(ty   20)' not in l:
            continue
        m = re.search(r'0x([0-9a-f]+)\s+(\S+)$', l.strip())
        if m:
            syms[m.group(2)] = int(m.group(1), 16) + base
    return syms


def line_table(path, lo, hi):
    cur, rows = None, {}
    for l in run([OBJDUMP, '--dwarf=decodedline', path]).splitlines():
        m = FILE_RE.search(l.strip())
        if m:
            cur = m.group(1)
            continue
        m = ROW_RE.match(l)
        if m:
            cur, ln, addr = m.group(1), int(m.group(2)), int(m.group(3), 16)
        else:
            m = CONT_RE.match(l)
            if not (m and cur):
                continue
            ln, addr = int(m.group(1)), int(m.group(2), 16)
        if lo <= addr < hi:
            rows[addr] = (cur, ln)
    return rows


def main():
    obj = sys.argv[1] if len(sys.argv) > 1 else os.path.join(CRATE, 'cref', 'real_tu.obj')
    sym = sys.argv[2] if len(sys.argv) > 2 else 'rcd_demosaic._omp_fn.0'
    syms = symbols(obj)
    lo = syms[sym]
    hi = min(a for a in syms.values() if a > lo)
    table = line_table(obj, lo, hi)
    by_line = collections.defaultdict(list)
    loose = []
    for l in run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', 'intel',
                  '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, obj]).splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(\S+)', l)
        if not m:
            continue
        f = table.get(int(m.group(1), 16))
        if f is None:
            loose.append(m.group(2))
            continue
        by_line[(os.path.basename(f[0]), f[1])].append(m.group(2))
    print('%s: 0x%x..0x%x, %d instructions, %d unattributed'
          % (sym, lo, hi, sum(len(v) for v in by_line.values()) + len(loose), len(loose)))
    for key in sorted(by_line):
        c = collections.Counter(by_line[key])
        print('%-10s %5d  %s' % (key[0], key[1],
                                 ' '.join('%s x%d' % (a, b) if b > 1 else a
                                          for a, b in sorted(c.items()))))


main()
