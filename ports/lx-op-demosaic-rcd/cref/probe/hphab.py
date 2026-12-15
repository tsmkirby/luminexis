"""Does the horizontal high pass use a different association from the vertical one?

`cref/probe/forest.py --sqrf` prints twelve trees over the five source statements, and they do
not agree. The two *vertical* sites (`rcd.c:189`, `:209`, at bb 96 and bb 136/159) get one tree:

    ((a3 + b3) - b1) + ((6*a0 - a1) - 3*(a2 + b2))

The *horizontal* site (`rcd.c:205`) is SLP-vectorised: bb 141 has four lanes with four different
trees, and the loop's peeled iterations (bb 144, 147, 151, 152) have four more. So the shipped
horizontal pass is not one expression at all - which lane a column lands in decides its
rounding.

This measures whether a single alternative tree for the horizontal pass does better than the
vertical one, which says whether the effect is worth transcribing per lane.

    python cref/probe/hphab.py
"""

import os
import re
import shutil
import subprocess

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = CRATE + r'\src\rcd.rs'
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

CURRENT = """#[inline]
fn hp7_h(c: &[f32], indx: usize) -> f32 {
    sqrf(hp7(
        c[indx - 3],
        c[indx - 1],
        c[indx + 1],
        c[indx + 3],
        c[indx - 2],
        c[indx + 2],
        c[indx],
    ))
}"""

# The four peeled-iteration trees, written in this statement's own tap order
# (a3,a1,b1,b3,a2,b2,a0) = (c-3, c-1, c+1, c+3, c-2, c+2, c).
H = {
    # bb 144 (_724):  ((6a0 + (a3 + b1)) - ((3(a1 + b3)) + (a2 + b2)))
    'bb144': """    let centre = a0 * 6.0;
    let outer = a3 + b1;
    let sum = centre + outer;
    let near = a1 + b3;
    let scaled = near * 3.0;
    let far = a2 + b2;
    let sub = scaled + far;
    sqrf(sum - sub)""",
    # bb 147 (_769): ((a1 + b3) - a0) + ((6a2 - b2) - 3(a3 + b1))
    'bb147': """    let s = a1 + b3;
    let d = s - a0;
    let t = a2 * 6.0 - b2;
    let u = a3 + b1;
    let v = u * 3.0;
    let w = t - v;
    sqrf(d + w)""",
    # bb 151 (_365): ((b3 + a3) - b1) + ((6b2 - a2) - 3(a0 + a1))
    'bb151': """    let s = b3 + a3;
    let d = s - b1;
    let t = b2 * 6.0 - a2;
    let u = a0 + a1;
    let v = u * 3.0;
    let w = t - v;
    sqrf(d + w)""",
    # bb 152 (_805): ((6b2 - a2) - 3(a1 + b3)) + ((a0 + a3) - b1)
    'bb152': """    let t = b2 * 6.0 - a2;
    let u = a1 + b3;
    let v = u * 3.0;
    let w = t - v;
    let s = a0 + a3;
    let d = s - b1;
    sqrf(w + d)""",
}

TEMPLATE = """#[inline]
fn hp7_h(c: &[f32], indx: usize) -> f32 {
    let (a3, a1, b1, b3) = (c[indx - 3], c[indx - 1], c[indx + 1], c[indx + 3]);
    let (a2, b2, a0) = (c[indx - 2], c[indx + 2], c[indx]);
%s
}"""


def score():
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed'], cwd=CRATE, capture_output=True, text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def main():
    original = open(SRC).read()
    assert CURRENT in original, 'hp7_h pattern absent'
    base = score()
    print('baseline (vertical tree for both) %d' % base)
    backup = SRC + '.hph'
    shutil.copyfile(SRC, backup)
    try:
        for label, body in H.items():
            new = TEMPLATE % body
            open(SRC, 'w').write(original.replace(CURRENT, new, 1))
            got = score()
            if got is None:
                print('%-40s build failed' % label)
                continue
            print('%-40s %8d  (%+d)' % (label, got, got - base))
    finally:
        open(SRC, 'w').write(original)
        os.unlink(backup)


main()
