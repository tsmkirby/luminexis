"""Compare one function's machine code between two PE objects.

P4-37 §1 compared whole `.text` sections and found them identical, which is the right check for
"our rebuild is the shipped object". The gate needs a narrower one: the *harness executable* whose
output the digest table records must have the shipped object's `rcd_demosaic` and `demosaic_ppg`
in it, function for function, because those are the bytes the port transcribes. Whole-`.text`
equality cannot answer that - a harness is a different translation unit, with different neighbours
and different addresses - so this compares each function's own bytes.

Function extents come from the symbol table; the bytes come from the section the symbol lives in,
read out of the PE file at its own `File off`.

    python cref/probe/fnbytes.py <reference.obj> <candidate.obj> [--symbols a,b]
"""

import re
import subprocess
import sys

SHIPPED = ('C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/plugins/'
           'CMakeFiles/demosaic.dir/introspection_demosaic.c.obj')
DEFAULT = ('rcd_demosaic', 'rcd_demosaic._omp_fn.0', 'demosaic_ppg', 'demosaic_ppg._omp_fn.0',
           'demosaic_ppg._omp_fn.1')


def sections(obj):
    """name -> (file_offset, size) from `objdump -h`."""
    out = subprocess.run(['objdump', '-h', obj], capture_output=True, text=True).stdout
    secs = {}
    for line in out.splitlines():
        m = re.match(r'^\s*(\d+)\s+(\S+)\s+([0-9a-f]{8})\s+[0-9a-f]{8}\s+[0-9a-f]{8}\s+'
                     r'([0-9a-f]{8})', line)
        if m:
            secs[m.group(2)] = (int(m.group(4), 16), int(m.group(3), 16))
    return secs


def symbols(obj):
    """`name -> (section, offset, size)` from `objdump -t`."""
    out = subprocess.run(['objdump', '-t', obj], capture_output=True, text=True).stdout
    rows = {}
    for line in out.splitlines():
        m = re.match(r'^\[[\s\d]+\]\(sec\s+(\d+)\)\(fl\s+0x([0-9a-f]+)\)\(ty\s+([0-9a-f]+)\)'
                     r'.*?\s([0-9a-f]{8})\s(\S+)$', line.strip())
        if m and m.group(3) in ('20', '21'):   # function types
            rows[m.group(5)] = (int(m.group(4), 16), None)
        m2 = re.match(r'^([0-9a-f]{8,16})\s+\S+\s+\S+\s+\S+\s+\S+\s+(\S+)$', line.strip())
        if m2:
            rows.setdefault(m2.group(2), (int(m2.group(1), 16), None))
    return rows


def ordered(obj):
    """Yield (name, addr) in address order for functions, using `nm -n`."""
    out = subprocess.run(['nm', '-n', '--defined-only', obj], capture_output=True, text=True).stdout
    rows = []
    for line in out.splitlines():
        p = line.split()
        if len(p) >= 3 and p[-2] in 'tT':
            rows.append((int(p[0], 16), p[-1]))
    rows.sort()
    return rows


def blob(obj):
    return open(obj, 'rb').read()


def function_bytes(obj, want):
    """`name -> bytes` for the wanted functions, clipped to the next symbol in the section."""
    secs = sections(obj)
    rows = ordered(obj)
    data = blob(obj)
    # .text is section 0 in these objects; take its file offset and extent
    text_off, text_size = secs.get('.text', (0, 0))
    out = {}
    for i, (addr, name) in enumerate(rows):
        if name not in want:
            continue
        end = rows[i + 1][0] if i + 1 < len(rows) else text_size
        end = min(end, text_size)
        if addr >= text_size:
            continue
        out[name] = data[text_off + addr: text_off + end]
    return out


def main():
    ref = sys.argv[1] if len(sys.argv) > 1 else SHIPPED
    want = list(DEFAULT)
    for i, a in enumerate(sys.argv):
        if a == '--symbols':
            want = sys.argv[i + 1].split(',')
    a = function_bytes(ref, want)
    print('reference %s' % ref)
    for cand in sys.argv[2:]:
        if cand == '--symbols' or cand in want:
            continue
        b = function_bytes(cand, want)
        print('candidate %s' % cand)
        for name in want:
            x, y = a.get(name), b.get(name)
            if x is None:
                print('   %-26s not in reference' % name)
                continue
            if y is None:
                print('   %-26s not in candidate' % name)
                continue
            if x == y:
                print('   %-26s IDENTICAL  %6d B' % (name, len(x)))
                continue
            n = min(len(x), len(y))
            first = next((i for i in range(n) if x[i] != y[i]), n)
            print('   %-26s differs    ref %6d B  cand %6d B  first +0x%x'
                  % (name, len(x), len(y), first))


main()
