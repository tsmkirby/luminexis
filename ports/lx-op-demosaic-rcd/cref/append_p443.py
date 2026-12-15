"""Append (or replace) the P4-43 section of `docs/tasks/P4-30-result.md`.

P4-43's rules ask for the result section to be written before the work runs out of room, so this
script owns it: it rewrites everything from the `## P4-43` heading onwards, which makes the
section idempotent while the numbers are being filled in.

    python cref/append_p443.py            # rewrite the section from cref/p443.md
"""

import os

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DOC = r'C:\Dev\LUMINEXIS\docs\tasks\P4-30-result.md'


def main():
    body = open(os.path.join(CRATE, 'cref', 'p443.md'), encoding='utf-8').read()
    text = open(DOC, encoding='utf-8').read()
    marker = '\n## P4-43'
    at = text.find(marker)
    if at >= 0:
        text = text[:at]
    open(DOC, 'w', encoding='utf-8').write(text.rstrip('\n') + '\n\n' + body.strip('\n') + '\n')
    print('wrote', DOC, len(open(DOC, encoding='utf-8').read().splitlines()), 'lines')


main()
