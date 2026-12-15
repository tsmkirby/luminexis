"""Show where the port's final planes differ from the shipped build's, with the values.

`cref/stages.py` says the intermediate planes agree to within a few hundred lanes and the last
three do not agree at all, which cannot be downstream of a 37-lane difference - so the comparison
or the dump must be wrong for those three. This prints the actual numbers.

    python cref/stageshow.py <fixture> [plane]
"""

import struct
import sys
import os

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'


def load(path):
    b = open(path, 'rb').read()
    return struct.unpack('<%df' % (len(b) // 4), b)


def main():
    plane = sys.argv[1] if len(sys.argv) > 1 else 'r0'
    a = load(os.path.join(CRATE, 'cref', 'stages_ship', plane + '.f32'))
    b = load(os.path.join(CRATE, 'cref', 'stages_port', plane + '.f32'))
    print('%s: %d lanes' % (plane, len(a)))
    shown = 0
    for k in range(len(a)):
        if struct.pack('<f', a[k]) == struct.pack('<f', b[k]):
            continue
        row, col = divmod(k, 112)
        print('  [%3d,%3d] ship %-16r port %-16r' % (row, col, a[k], b[k]))
        shown += 1
        if shown >= 12:
            break
    same = sum(1 for k in range(len(a)) if struct.pack('<f', a[k]) == struct.pack('<f', b[k]))
    print('  identical: %d of %d' % (same, len(a)))


main()
