"""Run `examples/where` over the windowed captures: which step writes the differing lanes?

`reconstructed_lanes_match_the_capture` reports a total. This says what it is made of, so the
next statement to transcribe is chosen by measurement rather than by reading order. Each
differing lane is attributed to the step that wrote it (step 3 writes green at a red or blue
site; step 4.2 writes the opposite colour at a red or blue site; step 4.3 writes red and blue at
a green site), to RCD's written interior or PPG's surviving ring, and to its distance from the
written edge.

    python cref/whereat.py                  # every windowed capture
    python cref/whereat.py canon nikon_z_9  # a subset
"""

import json
import os
import re
import subprocess
import sys

FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
EXE = os.path.join(CRATE, 'target', 'release', 'examples', 'where.exe')
TABLE = json.load(open(os.path.join(CRATE, 'tests', 'cref-ship.json')))


def meta(path):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(path).read()))


def main():
    picks = sys.argv[1:]
    for name in sorted(TABLE):
        rec = TABLE[name]
        if rec['margin'] == 0:
            continue
        if picks and not any(p in name for p in picks):
            continue
        p = os.path.join(FIX, name)
        owh, oww = rec['output_wh'][1], rec['output_wh'][0]
        # The window's frame origin, from the capture's own record of where it was cut.
        j = meta(p + '.json')
        ox = j['window']['x'] - rec['margin']
        oy = j['window']['y'] - rec['margin']
        args = [EXE, p + '.in.f32', str(rec['buffer_wh'][0]), str(rec['buffer_wh'][1]),
                rec['filters'], repr(rec['scaler']), p + '.out.f32', str(ox), str(oy),
                str(rec['margin']), str(oww), str(owh)]
        r = subprocess.run(args, capture_output=True, text=True)
        if r.returncode:
            print('%-46s FAILED %s' % (name[:46], r.stderr.strip()[:70]))
            continue
        print(r.stdout.rstrip())


main()
