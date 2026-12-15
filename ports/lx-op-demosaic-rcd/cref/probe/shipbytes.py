"""Is a candidate object's `rcd_demosaic` the shipped object's, instruction for instruction?

P4-37 §1 proved `cref/build_real_tu.cmd` reproduces the shipped translation unit's `.text` byte
for byte. The digest table needs something narrower and stronger: the *executable* whose output
`tests/cref-ship.json` records must contain the shipped object's `rcd_demosaic` and
`demosaic_ppg`, because those are the bytes the port transcribes.

    python cref/probe/shipbytes.py cref/real_tu.obj

Each function's bytes are read from the section it lives in, at its own file offset, and clipped
to the next symbol, so this compares functions rather than whole sections.
"""

import os
import re
import subprocess
import sys
import tempfile

SHIPPED = ('C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/plugins/'
           'CMakeFiles/demosaic.dir/introspection_demosaic.c.obj')
WANT = ('rcd_demosaic._omp_fn.0', 'rcd_demosaic', 'demosaic_ppg._omp_fn.0', 'demosaic_ppg')
TMP = tempfile.gettempdir()


def sections(obj):
    """`name -> (file_offset, size)` from `objdump -h`."""
    out = subprocess.run(['objdump', '-h', obj], capture_output=True, text=True).stdout
    secs = {}
    for line in out.splitlines():
        p = line.split()
        if len(p) >= 7 and re.fullmatch(r'\d+', p[0]):
            name = p[1]
            size = int(p[2], 16)
            try:
                off = int(p[5], 16)
            except ValueError:
                continue
            secs[name] = (off, size)
    return secs


def symbol_sections(obj):
    """`name -> (section name, offset, size)` from `objdump -t`."""
    hdr = subprocess.run(['objdump', '-h', obj], capture_output=True, text=True).stdout
    idx_name = {}
    for line in hdr.splitlines():
        p = line.split()
        if len(p) >= 7 and re.fullmatch(r'\d+', p[0]):
            idx_name[int(p[0])] = p[1]
    out = subprocess.run(['objdump', '-t', obj], capture_output=True, text=True).stdout
    rows = {}
    for line in out.splitlines():
        m = re.match(r'^\[[\s\d]+\]\(sec\s+(-?\d+)\)\(fl\s+0x[0-9a-f]+\)\(ty\s+([0-9a-f]+)\)'
                     r'.*?\s0x([0-9a-f]+)\s(\S+)\s*$', line.strip())
        if not m:
            continue
        # `objdump -t` numbers PE sections from 1 while `objdump -h` numbers them from 0.
        secidx, ty, addr, name = int(m.group(1)), m.group(2), int(m.group(3), 16), m.group(4)
        if ty not in ('20', '21') or secidx <= 0:
            continue
        rows[name] = (idx_name.get(secidx - 1, '?'), addr)
    return rows


def extents(obj):
    secs = sections(obj)
    syms = symbol_sections(obj)
    data = open(obj, 'rb').read()
    by_section = {}
    for name, (sec, addr) in syms.items():
        by_section.setdefault(sec, []).append((addr, name))
    out = {}
    for sec, items in by_section.items():
        if sec not in secs:
            continue
        off, size = secs[sec]
        items.sort()
        for i, (addr, name) in enumerate(items):
            end = items[i + 1][0] if i + 1 < len(items) else size
            end = min(end, size)
            out[name] = data[off + addr: off + end]
    return out


def main():
    ship = extents(SHIPPED)
    for cand in sys.argv[1:]:
        got = extents(cand)
        print('== %s' % os.path.basename(cand))
        for name in WANT:
            a, b = ship.get(name), got.get(name)
            if a is None:
                print('   %-24s shipped object has no such symbol' % name)
            elif b is None:
                print('   %-24s candidate has no such symbol (ship %d B)' % (name, len(a)))
            elif a == b:
                print('   %-24s IDENTICAL (%d B)' % (name, len(a)))
            else:
                n = min(len(a), len(b))
                first = next((i for i in range(n) if a[i] != b[i]), n)
                print('   %-24s differs: ship %d B, candidate %d B, first differ at +0x%x'
                      % (name, len(a), len(b), first))


main()
