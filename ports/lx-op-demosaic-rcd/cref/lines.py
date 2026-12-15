"""Per-source-line instruction census of `rcd_demosaic`, from debug line information.

`libdemosaic.dll.dbg` carries `-g` line info, so every instruction in
`rcd_demosaic._omp_fn.0` is attributed to a line of `rcd.c` (or of `math.h` for the inlined
helpers). This prints, per line, the multiset of mnemonics emitted there, which is the
fingerprint of the lowering for that statement. Run the same command on a build of our own
and the two columns can be compared statement by statement.

    python cref/lines.py dll            # the shipped object
    python cref/lines.py exe:<binary>   # any binary built with -g
    python cref/lines.py dll fp         # only the floating-point mnemonics
"""

import collections
import os
import re
import subprocess
import sys

OBJDUMP = r'C:\msys64\ucrt64\bin\objdump.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
DLL = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\lib\darktable\plugins\libdemosaic.dll'
DBG = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\build\lib\darktable\plugins\libdemosaic.dll.dbg'

FP = ('addss', 'subss', 'mulss', 'divss', 'maxss', 'minss', 'sqrtss', 'rcpss',
      'addps', 'subps', 'mulps', 'divps', 'maxps', 'minps', 'sqrtps', 'rcpps',
      'andps', 'andnps', 'orps', 'xorps', 'unpcklps', 'unpckhps', 'shufps', 'pshufd',
      'movlhps', 'movhlps', 'movhps', 'movlps', 'cvtps2pd', 'cvtdq2ps')

FILE_RE = re.compile(r'(\S+\.(?:c|h|cc)):\s*$')
ROW_RE = re.compile(r'^\s*(\S+\.(?:c|h|cc))\s+(\d+)\s+0x([0-9a-f]+)')
CONT_RE = re.compile(r'^\s*(\d+)\s+0x([0-9a-f]+)')


def run(args):
    p = subprocess.run(args, capture_output=True, text=True, errors='replace')
    return p.stdout


def line_table(path, lo, hi):
    out = run([OBJDUMP, '--dwarf=decodedline', path])
    cur, rows = None, {}
    for l in out.splitlines():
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


def symbols(path):
    out = run([OBJDUMP, '-t', path])
    syms = {}
    for l in out.splitlines():
        if '(ty   20)' not in l:  # FUNC only: section and end markers would truncate a range
            continue
        m = re.search(r'0x([0-9a-f]+)\s+(\S+)$', l.strip())
        if m:
            syms[m.group(2)] = int(m.group(1), 16)
    return syms


def disasm(path, lo, hi):
    out = run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', 'intel',
               '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, path])
    ins = []
    for l in out.splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(\S+)', l)
        if m:
            ins.append((int(m.group(1), 16), m.group(2)))
    return ins


def text_vma(path):
    """The .text VMA, so section-relative symbol values can be made absolute."""
    out = run([OBJDUMP, '-h', path])
    for l in out.splitlines():
        m = re.match(r'^\s*\d+\s+\.text\s+([0-9a-f]+)\s+([0-9a-f]+)', l)
        if m:
            return int(m.group(2), 16)
    return 0


def main():
    arg = sys.argv[1] if len(sys.argv) > 1 else 'dll'
    want_fp = len(sys.argv) > 2 and sys.argv[2] == 'fp'
    if arg == 'dll':
        dis_path, line_path, sym = DLL, DBG, 'rcd_demosaic._omp_fn.0'
    else:
        dis_path = arg.split(':', 1)[1]
        line_path, sym = dis_path, 'rcd_demosaic'
    syms = symbols(dis_path)
    base = text_vma(dis_path)
    syms = {n: a + base for n, a in syms.items()}
    lo = syms.get(sym)
    if lo is None:
        print('no symbol %s; have %s' % (sym, [n for n in syms if 'rcd' in n]))
        return
    hi = min(a for a in syms.values() if a > lo)
    print('%s: 0x%x .. 0x%x  (%d instructions)' % (sym, lo, hi, hi - lo))
    table = line_table(line_path, lo, hi)
    by_line = collections.defaultdict(list)
    for addr, mnem in disasm(dis_path, lo, hi):
        fl = table.get(addr)
        if fl is None:
            continue
        if want_fp and mnem not in FP:
            continue
        by_line[(fl[0], fl[1])].append(mnem)
    for key in sorted(by_line, key=lambda k: (os.path.basename(k[0]), k[1])):
        c = collections.Counter(by_line[key])
        print('%-10s %5d  %s' % (os.path.basename(key[0]), key[1],
                                 ' '.join('%s×%d' % (k, v) if v > 1 else k
                                          for k, v in sorted(c.items()))))


main()
