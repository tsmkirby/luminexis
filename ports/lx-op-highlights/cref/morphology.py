# Generate the exact dilation rings from the source expressions (segmentation.c:111–208).
from pathlib import Path
import re
here = Path(__file__).resolve().parent
source = here.parents[2] / 'spikes/s4_dt_build/src/src/iop/hlreconstruct/segmentation.c'
body = source.read_text().split('static inline int _test_dilate',1)[1].split('static inline void _dilating',1)[0]
groups = re.findall(r'retval\s*=\s*(.*?);',body,re.S)[1:]
rings = []
for group in groups:
    offsets = []
    for term in re.findall(r'img\[i([^\]]*)\]',group):
        row = col = 0
        for sign, atom in re.findall(r'([+-])(w[1-8]|\d+)',term.replace(' ','')):
            value = int(atom[-1]) if atom.startswith('w') else int(atom)
            value *= 1 if sign == '+' else -1
            if atom.startswith('w'): row += value
            else: col += value
        offsets.append((row,col))
    rings.append(offsets)
assert len(rings)==8
output = '// SPDX-License-Identifier: GPL-3.0-or-later\n// Generated from hlreconstruct/segmentation.c by cref/morphology.py.\n'
output += 'pub(super) const RINGS: [&[(isize, isize)]; 8] = [\n'
for ring in rings:
    output += '    &[' + ', '.join(str(pair) for pair in ring) + '],\n'
output += '];\n'
(here.parent / 'src/morphology.rs').write_text(output)
