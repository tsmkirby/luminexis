"""Diff the per-source-line instruction mix of the shipped DLL against a rebuild.

Both are `rcd.c`, compiled from the same file. The line table maps each instruction to the
statement that produced it, so a line whose mnemonic multiset differs is a statement gcc
lowered differently in the two builds - which is exactly the "remaining lowering" a port has
to transcribe.

    python cref/diff.py cref/dbg_ship.exe
"""

import collections
import os
import re
import subprocess
import sys

OBJDUMP = r'C:\msys64\ucrt64\bin\objdump.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DLL = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\lib\darktable\plugins\libdemosaic.dll'
DBG = r'C:\Dev\LUMINEXIS\spikes\s4_dt_build\build\lib\darktable\plugins\libdemosaic.dll.dbg'

FP = {'addss', 'subss', 'mulss', 'divss', 'maxss', 'minss', 'sqrtss', 'rcpss',
      'addps', 'subps', 'mulps', 'divps', 'maxps', 'minps', 'sqrtps', 'rcpps',
      'andps', 'andnps', 'orps', 'xorps', 'unpcklps', 'unpckhps', 'shufps', 'pshufd',
      'movlhps', 'movhlps', 'movhps', 'movlps', 'cvtps2pd', 'cvtdq2ps', 'cmpltss',
      'cmppss', 'cmpps', 'blendps', 'dpps', 'haddps', 'roundss', 'roundps'}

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
        if '(ty   20)' not in l:  # FUNC only, so a section marker cannot bound the range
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


def census(dis_path, line_path, sym):
    syms = symbols(dis_path)
    lo = syms[sym]
    hi = min(v for v in syms.values() if v > lo)
    table = line_table(line_path, lo, hi)
    out = run([OBJDUMP, '-d', '--no-show-raw-insn', '-M', 'intel',
               '--start-address=0x%x' % lo, '--stop-address=0x%x' % hi, dis_path])
    by = collections.defaultdict(collections.Counter)
    for l in out.splitlines():
        m = re.match(r'^\s+([0-9a-f]+):\s+(\S+)', l)
        if not m:
            continue
        fl = table.get(int(m.group(1), 16))
        if fl:
            by[(os.path.basename(fl[0]), fl[1])][m.group(2)] += 1
    return by


def fmt(c):
    return ' '.join('%s×%d' % (k, v) if v > 1 else k for k, v in sorted(c.items()))


def main():
    ours = sys.argv[1]
    a = census(DLL, DBG, 'rcd_demosaic._omp_fn.0')
    b = census(ours, ours, 'rcd_demosaic')
    keys = sorted(set(a) | set(b), key=lambda k: (k[0], k[1]))
    same = 0
    for k in keys:
        ca, cb = a.get(k, collections.Counter()), b.get(k, collections.Counter())
        # compare only the floating-point shape: register allocation and moves are noise.
        fa = collections.Counter({m: n for m, n in ca.items() if m in FP})
        fb = collections.Counter({m: n for m, n in cb.items() if m in FP})
        if fa == fb:
            same += 1
            continue
        print('\n%s:%d' % k)
        print('   dll   %s' % (fmt(fa) or '-'))
        print('   ours  %s' % (fmt(fb) or '-'))
    print('\n%d of %d source lines have the same floating-point instruction mix' % (same, len(keys)))


main()
