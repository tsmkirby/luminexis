"""The emitted instruction stream for a range of `rcd.c` lines, in execution order.

`stream.py` does this for the shipped DLL (which needs the separate `.dbg`); this reads our own
`cref/real_tu.obj`, whose `.text` is byte identical to the shipped object's and which carries its
own line table. It is the specification the port is transcribed against.

    python cref/order.py 213 215
    python cref/order.py 241 255 intel
"""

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
    a, b = int(sys.argv[1]), int(sys.argv[2])
    syntax = sys.argv[3] if len(sys.argv) > 3 else 'intel'
    path = os.path.join(CRATE, 'cref', 'real_tu.obj')
    syms = symbols(path)
    lo = syms['rcd_demosaic._omp_fn.0']
    hi = min(v for v in syms.values() if v > lo)
    table = line_table(path, lo, hi)
    out = run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', syntax,
               '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, path])
    last = None
    for l in out.splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(.*)$', l)
        if not m:
            continue
        f = table.get(int(m.group(1), 16))
        if f is None or not (a <= f[1] <= b):
            continue
        if f[1] != last:
            print('\n--- %s:%d' % (os.path.basename(f[0]), f[1]))
            last = f[1]
        print('    %6s  %s' % (m.group(1), m.group(2).rstrip()))


main()
