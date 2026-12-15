"""Dump the emitted instruction stream for a range of source lines of `rcd_demosaic`.

Joins the decoded line table to the disassembly, so the operation order the shipped object
actually executes can be read against the C statement it came from.

    python cref/stream.py 213 216          # the shipped DLL
    python cref/stream.py 213 216 exe:cref/dbg_ship.exe
"""

import os
import re
import subprocess
import sys

OBJDUMP = r'C:\msys64\ucrt64\bin\objdump.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DLL = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\lib\darktable\plugins\libdemosaic.dll'
DBG = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\build\lib\darktable\plugins\libdemosaic.dll.dbg'

FILE_RE = re.compile(r'(\S+\.(?:c|h|cc)):\s*$')
ROW_RE = re.compile(r'^\s*(\S+\.(?:c|h|cc))\s+(\d+)\s+0x([0-9a-f]+)')
CONT_RE = re.compile(r'^\s*(\d+)\s+0x([0-9a-f]+)')


def run(args):
    return subprocess.run(args, capture_output=True, text=True, errors='replace').stdout


def text_vma(path):
    for l in run([OBJDUMP, '-h', path]).splitlines():
        m = re.match(r'^\s*\d+\s+\.text\s+([0-9a-f]+)\s+([0-9a-f]+)', l)
        if m:
            return int(m.group(2), 16)
    return 0


def symbols(path):
    base = text_vma(path)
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
    arg = sys.argv[3] if len(sys.argv) > 3 else 'dll'
    if arg == 'dll':
        dis_path, line_path, sym = DLL, DBG, 'rcd_demosaic._omp_fn.0'
    else:
        dis_path = arg.split(':', 1)[1]
        line_path, sym = dis_path, 'rcd_demosaic'
    syms = symbols(dis_path)
    lo = syms[sym]
    hi = min(v for v in syms.values() if v > lo)
    table = line_table(line_path, lo, hi)
    out = run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', 'intel',
               '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, dis_path])
    last = None
    for l in out.splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(.*)$', l)
        if not m:
            continue
        addr = int(m.group(1), 16)
        fl = table.get(addr)
        if not fl or not (a <= fl[1] <= b):
            continue
        tag = '%4d' % fl[1]
        if tag != last:
            print('\n--- %s:%d' % (os.path.basename(fl[0]), fl[1]))
            last = tag
        print('    %s:%s' % (m.group(1), m.group(2).rstrip()))


main()
