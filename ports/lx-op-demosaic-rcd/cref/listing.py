"""The whole `rcd_demosaic._omp_fn.0` as `addr  rcd.c:line  instruction`, in execution order.

This is the transcription worksheet for P4-39: `cref/real_tu.obj` is the shipped object's own
`.text` (P4-37 §1), so the sequence below *is* the specification the Rust port reproduces.

    python cref/listing.py > cref/probe/rcd_omp.lst
    python cref/listing.py --fp            # only the floating-point instructions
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
            rows[addr] = (os.path.basename(cur), ln)
    return rows


def main():
    fp_only = '--fp' in sys.argv
    path = os.path.join(CRATE, 'cref', 'real_tu.obj')
    syms = symbols(path)
    lo = syms['rcd_demosaic._omp_fn.0']
    hi = min(v for v in syms.values() if v > lo)
    table = line_table(path, lo, hi)
    for l in run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', 'intel',
                  '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, path]).splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(\S+)\s*(.*)$', l)
        if not m:
            continue
        mnem = m.group(2)
        if fp_only and not re.match(r'^(add|sub|mul|div|max|min|sqrt|rcp|and|andn|or|xor|cmp|unpck|shuf|pshuf|mov[lh]|movh|l|insert|extract|blend|cvt|hadd|dpp|ps)', mnem):
            continue
        f = table.get(int(m.group(1), 16))
        where = '%-8s %4d' % (f[0], f[1]) if f else '%-8s    -' % '?'
        print('%8s  %s  %-7s %s' % (m.group(1), where, mnem, m.group(3).strip()))


main()
