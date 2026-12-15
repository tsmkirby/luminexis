"""What does each hoisted cursor in step 2's epilogue address, in taps?

`cref/probe/forest.py --raw --bb 115/116` prints the epilogue with its cursor arithmetic unresolved,
because leaves are labelled by group rather than by index. This evaluates that arithmetic concretely
for one row and one `tileCols`, and reports each `MEM <vector(2) float>` load as the tap it supplies
to the two lanes the two-column epilogue writes.

Step 2's loop steps two columns per iteration, so consecutive cells are two floats apart and a
4-float contiguous load holds **two** cells' values; gcc loads two `vector(2)` chunks, concatenates
them, and deinterleaves with `VEC_PERM_EXPR <.., {0,2}>` or `{1,3}`. So a load at float base `B`
supplies tap `B - col0` (perm `{0,2}`) or tap `B + 1 - col0` (perm `{1,3}`) to both lanes.

    python cref/probe/epiaddr.py [row] [tile_cols] [parity]
"""

import sys

W = 112
OFF64 = 1 << 64

row = int(sys.argv[1]) if len(sys.argv) > 1 else 2
tileCols = int(sys.argv[2]) if len(sys.argv) > 2 else W
p = int(sys.argv[3]) if len(sys.argv) > 3 else 0

start = 2 + p
indx = row * W + start
lp = indx >> 1

# bb 106/108/109: bounds and trip counts, straight from the dump.
_2519 = tileCols - 5 - p
_2513 = (_2519 >> 1) + 1
bnd5352 = _2519 >> 3
nvmvf = bnd5352 * 4
bnd5415 = (_2513 - nvmvf) >> 1

col0 = row * W + start + 2 * nvmvf
# bb 115's base: `_2107 = (row*56 + body)*2 + p`, which is col0 - 2.
base = (row * 56 + nvmvf) * 2 + p
assert base == col0 - 2, (base, col0)

print('row %d tileCols %d p %d: %d iterations = body %d + epilogue %d x 2 + tail %d'
      % (row, tileCols, p, _2513, nvmvf, bnd5415, _2513 - nvmvf - 2 * bnd5415))
print('  epilogue pair 1 starts at column %d of row %d; pair 2 (if %d > 1) at %d'
      % (col0 % W, row, bnd5415, col0 % W + 4))

LOADS = {
    # bb 115
    '5421 (a -1)': base - 1,
    '5426 (a -111)': base - 111,
    '5431 (a +113)': base + 113,
    '5443 (a +1)': base + 1,
    '5456 (a -109)': base - 109,
    '5468 (a +115)': base + 115,
}
print('  bb 115 loads (base = col0 - 2):')
for name, b in LOADS.items():
    lo = b - col0
    print('    %-16s float %5d  row %+d col %+d  -> perm{0,2} tap %+3d   perm{1,3} tap %+3d'
          % (name, b, b // W - row, b % W - col0 % W, lo, lo + 1))

print('  the permutes bb 115 applies:')
print('    vect__2395.5424_2407  perm{1,3} of 5421 -> tap %+d   (added to the near sum, = centre)'
      % (LOADS['5421 (a -1)'] - col0 + 1))
print('    vect__2395.5440_642   perm{0,2} of 5421 -> tap %+d' % (LOADS['5421 (a -1)'] - col0))
print('    vect__2383.5429_826   perm{1,3} of 5426 -> tap %+d' % (LOADS['5426 (a -111)'] - col0 + 1))
print('    vect__2383.5454_654   perm{0,2} of 5426 -> tap %+d' % (LOADS['5426 (a -111)'] - col0))
print('    vect__2374.5434_822   perm{1,3} of 5431 -> tap %+d' % (LOADS['5431 (a +113)'] - col0 + 1))
print('    vect__2374.5465_662   perm{0,2} of 5431 -> tap %+d' % (LOADS['5431 (a +113)'] - col0))
print('    vect__2390.5446_647   perm{0,2} of 5443 -> tap %+d' % (LOADS['5443 (a +1)'] - col0))
print('    vect__2379.5459_658   perm{0,2} of 5456 -> tap %+d' % (LOADS['5456 (a -109)'] - col0))
print('    vect__2369.5471_146   perm{0,2} of 5468 -> tap %+d' % (LOADS['5468 (a +115)'] - col0))
