"""Append a Markdown fragment to a file, keeping the existing encoding and line endings.

`docs/tasks/P4-30-result.md` is the running record the tasks append to. PowerShell's `>>` and
`Out-File` re-encode and can rewrite CRLF, so this reads bytes, appends UTF-8, and leaves the
existing content byte for byte.

    python cref/appenddoc.py <target.md> <fragment.md>
"""

import sys


def main():
    target, fragment = sys.argv[1], sys.argv[2]
    old = open(target, 'rb').read()
    new = open(fragment, 'rb').read().decode('utf-8')
    crlf = b'\r\n' in old
    if crlf:
        new = new.replace('\r\n', '\n').replace('\n', '\r\n')
    if old and not old.endswith(b'\n'):
        old += b'\r\n' if crlf else b'\n'
    open(target, 'wb').write(old + new.encode('utf-8'))
    print('appended %d bytes to %s' % (len(new.encode('utf-8')), target))


main()
