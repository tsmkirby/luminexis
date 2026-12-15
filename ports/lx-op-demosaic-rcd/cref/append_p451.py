"""Append (or replace) the P4-51 CPU section of `docs/tasks/P4-30-result.md`.

P4-51 asks for the section to be written first and updated as the work goes, so this script owns
it: it rewrites everything from the `## P4-51` heading to the end, which keeps the section
idempotent while numbers are filled in.

    python cref/append_p451.py            # rewrite the section from cref/p451.md
"""

import os

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
DOC = r'C:\Dev\LUMINEXIS\docs\tasks\P4-30-result.md'


def main():
    body = open(os.path.join(CRATE, 'cref', 'p451.md'), encoding='utf-8').read()
    text = open(DOC, encoding='utf-8').read()
    marker = '\n## P4-51'
    at = text.find(marker)
    if at >= 0:
        text = text[:at]
    open(DOC, 'w', encoding='utf-8').write(text.rstrip('\n') + '\n\n' + body.strip('\n') + '\n')
    print('wrote', DOC, len(open(DOC, encoding='utf-8').read().splitlines()), 'lines')


main()
