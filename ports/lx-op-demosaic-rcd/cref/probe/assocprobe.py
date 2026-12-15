"""A cheap two-point probe of `cref/probe/assocsearch.py`.

The search enumerates candidate associations and scores each against the shipped build. This
answers the first question it asks, cheaply: does the high-pass association recover anything on
its own, with the gradient groupings held fixed? Then it reports which of the three groupings the
gradients want, one site at a time.

The result is what section 4 of the P4-39 note quotes: transcribing these nine statements moves
2,595,605 lanes to 2,507,982, i.e. about 3 %. The error compounds down the pipeline, which is why
the remaining ~35 statements matter too.

    python cref/probe/assocprobe.py
"""

import os

HERE = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(HERE, 'assocsearch.py')).read().replace('\nmain()', '')
ns = {'__name__': 'assocsearch'}
exec(compile(src, 'assocsearch', 'exec'), ns)
build_and_score = ns['build_and_score']
GROUPINGS = ns['GROUPINGS']

REF = 'harness_ship.exe'

print('--- high-pass association, gradients held at ac_bd')
for high_on in (False, True):
    d, r = build_and_score('pr_hp_%s' % int(high_on), high_on, ['ac_bd'] * 4, REF)
    print('    high_on=%-5s differ=%-10s rcd=%s' % (high_on, d, r))

print('--- gradient groupings, one site changed at a time (high pass on)')
base = ['ac_bd'] * 4
for site in range(4):
    for g in sorted(GROUPINGS):
        combo = list(base)
        combo[site] = g
        if combo == base:
            continue
        d, r = build_and_score('pr_g%d_%s' % (site, g), True, combo, REF)
        print('    site %d -> %-6s differ=%-10s rcd=%s' % (site, g, d, r))
