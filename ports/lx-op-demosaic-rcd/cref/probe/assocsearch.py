"""Find the shipped build's association for `rcd.c` by search against the reference build.

Hand-reading gcc's SLP permutations is error-prone, so this determines them the way P4-37
determined the tile phase: enumerate the candidate parenthesisations and score each against
`harness_ship.exe`. Whichever combination reaches 0 *is* the shipped lowering, verified by the
oracle rather than argued from a disassembly.

Two families are parameterised:

- the five seven-tap high passes, shared: `-ffast-math` association is deterministic and all
  five sites carry the same tree, so one choice covers them;
- the four cardinal gradient sums of step 3, one choice each. gcc builds a four-lane SLP vector
  from the magnitudes and reduces it as `(l0 + l2) + (l1 + l3)`; the lane order is a
  permutation, so each site is one of three unordered groupings of its four terms.

    python cref/probe/assocsearch.py            # the whole grid, 3^4 + high-pass variants
    python cref/probe/assocsearch.py --jobs 12
"""

import itertools
import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SRC = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop/demosaicing'
IEEE = ['-O3', '-DNDEBUG', '-fno-fast-math', '-std=c99']

# The three distinct unordered groupings of four values, as trees over a b c d.
GROUPINGS = {
    'ac_bd': '(({0} + {2}) + ({1} + {3}))',
    'ab_cd': '(({0} + {1}) + ({2} + {3}))',
    'ad_bc': '(({0} + {3}) + ({1} + {2}))',
}

# The high-pass association, from the GIMPLE: `((a + d) - c) + ((g*6 - b) - ((e+f)*3))`.
HIGH = '(({a} + {d}) - {c}) + (({g} * 6.0f - {b}) - (({e} + {f}) * 3.0f))'

GRAD_SITES = [
    ('N', ['fabsf(cfa[indx - w1] - cfa[indx + w1])', 'fabsf(cfai - cfa[indx - w2])',
           'fabsf(cfa[indx - w1] - cfa[indx - w3])', 'fabsf(cfa[indx - w2] - cfa[indx - w4])']),
    ('S', ['fabsf(cfa[indx + w1] - cfa[indx - w1])', 'fabsf(cfai - cfa[indx + w2])',
           'fabsf(cfa[indx + w1] - cfa[indx + w3])', 'fabsf(cfa[indx + w2] - cfa[indx + w4])']),
    ('W', ['fabsf(cfa[indx -  1] - cfa[indx +  1])', 'fabsf(cfai - cfa[indx -  2])',
           'fabsf(cfa[indx -  1] - cfa[indx -  3])', 'fabsf(cfa[indx -  2] - cfa[indx -  4])']),
    ('E', ['fabsf(cfa[indx +  1] - cfa[indx -  1])', 'fabsf(cfai - cfa[indx +  2])',
           'fabsf(cfa[indx +  1] - cfa[indx +  3])', 'fabsf(cfa[indx +  2] - cfa[indx +  4])']),
]


def high(a, b, c, d, e, f, g):
    return HIGH.format(a=a, b=b, c=c, d=d, e=e, f=f, g=g)


def build_source(dst, high_on, grad_choice):
    """Write `rcd.c` with the high-pass and gradient associations applied."""
    text = open(os.path.join(SRC, 'rcd.c'), 'rb').read().decode('utf-8').replace('\r\n', '\n')

    if high_on:
        for old, new, n in [
            (('sqrf((cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3])'
              ' - 3.0f * (cfa[indx - w2] + cfa[indx + w2]) + 6.0f * cfa[indx])'),
             'sqrf(' + high('cfa[indx - w3]', 'cfa[indx - w1]', 'cfa[indx + w1]',
                            'cfa[indx + w3]', 'cfa[indx - w2]', 'cfa[indx + w2]',
                            'cfa[indx]') + ')', 2),
            (('sqrf((cfa[indx -  3] - cfa[indx -  1] - cfa[indx +  1] + cfa[indx +  3])'
              ' - 3.0f * (cfa[indx -  2] + cfa[indx +  2]) + 6.0f * cfa[indx])'),
             'sqrf(' + high('cfa[indx -  3]', 'cfa[indx -  1]', 'cfa[indx +  1]',
                            'cfa[indx +  3]', 'cfa[indx -  2]', 'cfa[indx +  2]',
                            'cfa[indx]') + ')', 1),
            (('sqrf((cfa[indx - w3 - 3] - cfa[indx - w1 - 1] - cfa[indx + w1 + 1]'
                    ' + cfa[indx + w3 + 3]) - 3.0f * (cfa[indx - w2 - 2] + cfa[indx + w2 + 2])'
              ' + 6.0f * cfa[indx])'),
             'sqrf(' + high('cfa[indx - w3 - 3]', 'cfa[indx - w1 - 1]', 'cfa[indx + w1 + 1]',
                            'cfa[indx + w3 + 3]', 'cfa[indx - w2 - 2]', 'cfa[indx + w2 + 2]',
                            'cfa[indx]') + ')', 1),
            (('sqrf((cfa[indx - w3 + 3] - cfa[indx - w1 + 1] - cfa[indx + w1 - 1]'
                    ' + cfa[indx + w3 - 3]) - 3.0f * (cfa[indx - w2 + 2] + cfa[indx + w2 - 2])'
              ' + 6.0f * cfa[indx])'),
             'sqrf(' + high('cfa[indx - w3 + 3]', 'cfa[indx - w1 + 1]', 'cfa[indx + w1 - 1]',
                            'cfa[indx + w3 - 3]', 'cfa[indx - w2 + 2]', 'cfa[indx + w2 - 2]',
                            'cfa[indx]') + ')', 1),
        ]:
            if text.count(old) != n:
                raise SystemExit('high-pass site count mismatch')
            text = text.replace(old, new)

    for (label, terms), choice in zip(GRAD_SITES, grad_choice):
        old = 'eps + ' + ' + '.join(terms)
        if text.count(old) != 1:
            raise SystemExit('gradient %s site not found once' % label)
        new = GROUPINGS[choice].format(*terms) + ' + eps'
        text = text.replace(old, '(' + new + ')')

    open(dst, 'wb').write(text.encode('utf-8'))


def build_and_score(tag, high_on, grad_choice, ref):
    src = os.path.join(D, 'probe', 'as_%s.c' % tag)
    build_source(src, high_on, grad_choice)
    exe = os.path.join(D, 'as_%s.exe' % tag)
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    body = ('#define RCD_FILE "%s"\n#define PPG_FILE "%s"\n#define BASICS_FILE "%s"\n'
            '#define PASSTHROUGH_FILE "%s"\n#include "harness_probe.c"\n'
            % (src.replace('\\', '/'), SRC + '/ppg.c', SRC + '/basics.c',
               SRC + '/passthrough.c'))
    drv = os.path.join(D, 'probe', 'asdrv_%s.c' % tag)
    open(drv, 'w').write(body)
    cmd = ' '.join([GCC] + IEEE + ['-I' + SRC, '-I' + D, '-I' + os.path.join(D, 'probe'),
                                   drv, '-o', exe, '-lm'])
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode:
        return None, p.stderr.strip().splitlines()[:2]
    out = subprocess.run([sys.executable, os.path.join(D, 'twoexe.py'), ref, exe],
                         cwd=CRATE, capture_output=True, text=True)
    row = next((l.split() for l in out.stdout.splitlines() if l.startswith('TOTAL')), None)
    return (int(row[1]), int(row[3])) if row else (None, None)


def main():
    ref = 'harness_ship.exe'
    print('%-28s %10s %10s' % ('gradient groupings N/S/W/E', 'differ', 'rcd'))
    best = None
    for high_on in (False, True):
        for combo in itertools.product(sorted(GROUPINGS), repeat=4):
            tag = ('h' if high_on else 'n') + '_' + '_'.join(combo)
            d, r = build_and_score(tag, high_on, combo, ref)
            if d is None:
                continue
            print('%-28s %10d %10d' % (','.join(combo), d, r))
            if best is None or d < best[0]:
                best = (d, high_on, combo)
            if d == 0:
                print('\nEXACT: high-pass %s, gradients %s'
                      % ('reassociated' if high_on else 'source order', ','.join(combo)))
                return
    print('\nbest: %s' % (best,))


main()
