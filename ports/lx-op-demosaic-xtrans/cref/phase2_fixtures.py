"""Run a shipped CPU mode against the pinned X-Trans mosaics."""
import argparse
import hashlib
import os
import struct
import subprocess
import sys

sys.dont_write_bytecode = True
from fixtures import BIN, CASES, PATTERN, WORK
from build_shipped import LIBRARY, LIBRARY_SHA256

EXTREME = ('extreme', 141, 127, 1, 4)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=['markesteijn-3', 'vng', 'fdc-hybrid', 'fdc-pure',
                                         'monochrome', 'photosite', 'dual', 'dual-mask', 'box3'])
    parser.add_argument('--threads', type=int, default=1)
    parser.add_argument('--probe', action='store_true',
                        help='keep output separately by mode and thread count under target/cref')
    args = parser.parse_args()
    if args.mode.startswith('fdc-') and args.threads != 1 and not args.probe:
        parser.error('the pinned FDC oracle uses one OpenMP thread; use --probe to compare other counts')
    env = dict(os.environ, OMP_NUM_THREADS=str(args.threads), OMP_DYNAMIC='FALSE',
               PATH=str(BIN) + ';' + os.environ['PATH'])
    if args.mode.startswith('dual'):
        if hashlib.sha256(LIBRARY.read_bytes()).hexdigest() != LIBRARY_SHA256:
            raise ValueError('unexpected shipped libdarktable.dll')
        env['LX_CREF_DARKTABLE_DLL'] = str(LIBRARY)
    dest = WORK / 'fixtures'
    output_dir = WORK / f'{args.mode}-omp{args.threads}' if args.probe else dest
    output_dir.mkdir(exist_ok=True)
    manifest = WORK.parents[1] / 'tests/cref-ship.sha256'
    digests = dict((name, digest) for digest, name in
                   (line.split('  ') for line in manifest.read_text().splitlines()))
    for name, w, h, dy, dx in [*CASES, ('xt5', 128, 128, 1, 1), EXTREME]:
        phase = ''.join(PATTERN[(y + dy) % 6][(x + dx) % 6]
                        for y in range(6) for x in range(6))
        inp = dest / (name + '.in.f32')
        out = output_dir / f'{name}.{args.mode}.f32'
        if name == EXTREME[0]:
            palette = (-2.0, 0.0, 2.0**-20, 0.125, 1.0, 4.0, 16.0)
            values = [palette[(x * 13 + y * 17 + x * y) % len(palette)]
                      for y in range(h) for x in range(w)]
            inp.write_bytes(struct.pack(f'<{len(values)}f', *values))
            print(f'{hashlib.sha256(inp.read_bytes()).hexdigest()}  {inp.name}')
        elif hashlib.sha256(inp.read_bytes()).hexdigest() != digests[inp.name]:
            raise ValueError(f'{inp} does not match the pinned Phase 1 input')
        worker_mode = '3' if args.mode == 'markesteijn-3' else args.mode
        subprocess.run([str(WORK / 'shipped.exe'), str(inp), str(w), str(h),
                        phase, str(out), worker_mode], check=True, env=env, timeout=120)
        print(f'{hashlib.sha256(out.read_bytes()).hexdigest()}  {out.name}')


if __name__ == '__main__':
    main()
