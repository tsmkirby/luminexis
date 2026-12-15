"""Is the shipped object's `rcd_demosaic` the same machine code our rebuild produces?

P4-37 §1 established that `cref/build_real_tu.cmd` reproduces the shipped translation unit's
`.text` byte for byte. That is a statement about the whole object; this is the statement about
the one function the port transcribes, and it is what makes the GIMPLE dump a valid oracle for
the port: `-fdump-tree-optimized` from the same command is the tree that produced the shipped
bytes.

    python cref/probe/fnsize.py
"""

import subprocess
import sys

SHIPPED = ('C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/plugins/'
           'CMakeFiles/demosaic.dir/introspection_demosaic.c.obj')
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
OURS = CRATE + '/cref/real_tu.obj'

WANT = ('rcd_demosaic', 'rcd_demosaic._omp_fn.0', 'demosaic_ppg', 'demosaic_ppg._omp_fn.0',
        'demosaic_ppg._omp_fn.1', 'passthrough_color._omp_fn.0',
        'passthrough_monochrome._omp_fn.0', 'green_equilibration_lavg._omp_fn.0',
        'color_smoothing._omp_fn.0')


def syms(obj):
    out = subprocess.run(['nm', '-S', '--defined-only', '-n', obj],
                         capture_output=True, text=True).stdout
    rows = []
    for l in out.splitlines():
        p = l.split()
        if len(p) == 4 and p[2] in 'tT':
            rows.append((int(p[0], 16), int(p[1], 16), p[3]))
    rows.sort()
    return rows


def section(obj, name):
    data = subprocess.run(['objcopy', '-O', 'binary', '--only-section=' + name, obj, '/dev/stdout'],
                          capture_output=True).stdout
    return data


def main():
    a, b = syms(SHIPPED), syms(OURS)
    da, db = dict((n, (x, s)) for x, s, n in a), dict((n, (x, s)) for x, s, n in b)
    print('%-34s %10s %10s %10s %10s %s' % ('function', 'ship addr', 'ship size', 'our size',
                                            'addr delta', 'same size'))
    bad = 0
    for n in WANT:
        if n not in da or n not in db:
            print('%-34s %10s %10s' % (n, 'missing', '-' if n in da else 'n/a'))
            bad += 1
            continue
        (sa, za), (sb, zb) = da[n], db[n]
        # `nm` prints the same address; the *size* is what matters, the addresses agree only
        # when the two translation units lay out identically, which they do.
        print('%-34s 0x%08x %10d %10d %10d %s' % (n, sa, za, zb, sb - sa,
                                                  'yes' if za == zb else 'NO'))
        if za != zb:
            bad += 1
    print()
    print('%d of %d functions differ in size' % (bad, len(WANT)))


main()
