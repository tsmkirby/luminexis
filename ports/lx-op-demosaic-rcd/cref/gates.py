"""Both gate-2 assertions' counts, now and with `div_rcp` reverted, in one run.

P4-43 is judged on two tolerance-0 assertions over different populations:

- `reconstructed_lanes_match_the_capture` over 9 windowed captures (8,294,400 lanes);
- `every_served_fixture_matches_the_reference_source`, a SHA-256 per fixture over the shipped
  object's own output, 33 fixtures at the frame phase.

`cref/score.py` reports the second as a lane count against either phase. This runs it with the
`rcpss` transcription and with it disabled, so the delta this session produced is measured rather
than inferred.

    python cref/gates.py
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
SRC = os.path.join(CRATE, 'src', 'rcd.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

BODY = """    debug_assert!(b > 0.0 && b.is_finite());
    let r = crate::rcp_table::rcpss_pos(b);
    a * crate::rcp_table::newton(b, r)
}"""
PLAIN = """    a / b
}"""


def gate():
    # `--nocapture` is required: the assertion's count is a `println!`, which libtest swallows on
    # a passing test. Without it this reports `None` exactly when the gate reaches 0.
    p = subprocess.run([CARGO, 'test', '--release', '--offline', '--test', 'oracle_pixels',
                        'reconstructed', '--', '--nocapture'], cwd=CRATE, capture_output=True,
                       text=True)
    for line in (p.stdout + p.stderr).splitlines():
        m = re.search(r'gate 2: (\d+) of (\d+) reconstructed lanes', line)
        if m:
            return int(m.group(1))
    return None


def digest():
    subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'dump'], cwd=CRATE,
                   capture_output=True)
    exe = os.path.join(CRATE, 'target', 'release', 'examples', 'dump.exe')
    out = {}
    for label, extra in (('frame', ['--frame']), ('window', [])):
        p = subprocess.run([sys.executable, os.path.join(CRATE, 'cref', 'score.py'), exe] + extra,
                           cwd=CRATE, capture_output=True, text=True)
        for line in p.stdout.splitlines():
            if line.startswith('TOTAL'):
                out[label] = (int(line.split()[1]), int(line.split()[-1]))
    return out


def report(label):
    g = gate()
    d = digest()
    print('  %-18s capture gate %8s   digest/frame %s   digest/window %s'
          % (label, g, d.get('frame'), d.get('window')), flush=True)


def main():
    original = open(SRC, encoding='utf-8').read()
    if BODY not in original:
        raise SystemExit('div_rcp body not found')
    backup = SRC + '.gates'
    shutil.copyfile(SRC, backup)
    try:
        report('with rcpss')
        open(SRC, 'w', encoding='utf-8').write(original.replace(BODY, PLAIN, 1))
        report('div (P4-42 state)')
    finally:
        open(SRC, 'w', encoding='utf-8').write(original)
        os.unlink(backup)
        subprocess.run([CARGO, 'build', '--release', '--offline'], cwd=CRATE, capture_output=True)


main()
