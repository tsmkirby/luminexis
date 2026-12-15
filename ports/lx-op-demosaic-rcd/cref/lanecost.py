"""What do the lane-keyed arms cost? A/B on the same crate, alternating so drift cannot fake it.

P4-43's later transcriptions add per-cell branches in the hot loops: step 2's two-cell epilogue tree
(`lpf_epilogue_cells` + `lpf_epilogue`), step 4.1's `Q_Stat` keying (`q_stat_body_cells` +
`q_stat_epilogue`), and PPG pass 2's per-row `guessy` split. The branches are compile-time shaped but
runtime evaluated, so the question is whether they measurably cost anything.

Each variant replaces one arm with the body's tree everywhere - the cheapest possible code - and the
script times the same `bench` workload with and without, alternating, reporting p50 of each.

    python cref/lanecost.py [rounds]
"""

import os
import re
import shutil
import subprocess
import sys

CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
RCD = os.path.join(CRATE, 'src', 'rcd.rs')
PPG = os.path.join(CRATE, 'src', 'ppg.rs')
CARGO = os.path.expandvars(r'%USERPROFILE%\.cargo\bin\cargo.exe')

# Each variant: (label, file, find, replace). The replacement keeps the arithmetic but drops the
# lane choice, so the comparison isolates the branch and the extra expression.
VARIANTS = [
    ('step 2 epilogue -> body', RCD,
     '            s.pq[lp] = if cell >= epi_first && cell < epi_last {\n'
     '                lpf_epilogue(&s.cfa, indx)\n'
     '            } else {\n'
     '                lpf_body(&s.cfa, indx)\n'
     '            };',
     '            s.pq[lp] = lpf_body(&s.cfa, indx);'),
    ('step 4.1 Q_Stat -> body', RCD,
     '            let q = if cell < body_cells {\n'
     '                q_stat_body(s.q_cd[indx3 + 1], s.q_cd[indx2], s.q_cd[indx4])\n'
     '            } else {\n'
     '                q_stat_epilogue(s.q_cd[indx3 + 1], s.q_cd[indx2], s.q_cd[indx4])\n'
     '            };',
     '            let q = q_stat_body(s.q_cd[indx3 + 1], s.q_cd[indx2], s.q_cd[indx4]);'),
    ('PPG guessy -> body', PPG,
     '                        let guessy = if j + border < height {\n'
     '                            let taps = pym + py_m;\n'
     '                            let mid = pc + taps;\n'
     '                            let scaled = mid * 2.0;\n'
     '                            let far = pym2 + py_m2;\n'
     '                            scaled - far\n'
     '                        } else {\n'
     '                            let lo = pym + pc;\n'
     '                            let mid = py_m + lo;\n'
     '                            let scaled = mid * 2.0;\n'
     '                            let far = py_m2 + pym2;\n'
     '                            scaled - far\n'
     '                        };',
     '                        let guessy = {\n'
     '                            let taps = pym + py_m;\n'
     '                            let mid = pc + taps;\n'
     '                            let scaled = mid * 2.0;\n'
     '                            let far = pym2 + py_m2;\n'
     '                            scaled - far\n'
     '                        };'),
]


def bench():
    p = subprocess.run([CARGO, 'run', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True, text=True)
    for line in p.stdout.splitlines():
        m = re.search(r'LX_THREADS=0.*p50 ([\d.]+) ms', line)
        if m:
            return float(m.group(1))
    return None


def main():
    rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 2
    originals = {p: open(p, encoding='utf-8').read() for p in (RCD, PPG)}
    backups = {p: p + '.lanecost' for p in originals}
    for p, b in backups.items():
        shutil.copyfile(p, b)
    try:
        results = {label: [] for label, *_ in VARIANTS}
        results['as written'] = []
        for _ in range(rounds):
            results['as written'].append(bench())
            for label, path, find, replace in VARIANTS:
                src = originals[path]
                if find not in src:
                    print('%-26s PATTERN ABSENT' % label)
                    continue
                open(path, 'w', encoding='utf-8').write(src.replace(find, replace, 1))
                results[label].append(bench())
                open(path, 'w', encoding='utf-8').write(originals[path])
        base = [x for x in results['as written'] if x]
        print('as written              %s ms' % ', '.join('%.1f' % x for x in base))
        for label, *_ in VARIANTS:
            vals = [x for x in results[label] if x]
            if vals and base:
                print('%-23s %s ms   delta %+.1f'
                      % (label, ', '.join('%.1f' % x for x in vals),
                         sum(vals) / len(vals) - sum(base) / len(base)))
    finally:
        for p, b in backups.items():
            shutil.copyfile(b, p)
            os.unlink(b)
        subprocess.run([CARGO, 'build', '--release', '--offline', '--example', 'bench'],
                       cwd=CRATE, capture_output=True)


main()
