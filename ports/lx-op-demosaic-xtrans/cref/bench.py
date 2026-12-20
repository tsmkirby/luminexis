"""Measure five full-frame runs per mode and thread count without image I/O in the timer."""
import argparse
import hashlib
import os
import subprocess
import sys

sys.dont_write_bytecode = True
from build_shipped import BIN, D, LIBRARY, LIBRARY_SHA256, WORK

MODES = ('1', '3', 'vng', 'monochrome', 'photosite', 'box3', 'dual', 'dual-mask',
         'fdc-hybrid', 'fdc-pure')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('modes', nargs='*')
    parser.add_argument('--threads', nargs='+', type=int, default=[1, 6, 16, 32])
    parser.add_argument('--engine', choices=['both', 'rust', 'shipped'], default='both')
    args = parser.parse_args()
    modes = args.modes or MODES
    if any(mode not in MODES for mode in modes):
        parser.error(f'available modes: {", ".join(MODES)}')
    target = D.parent / 'target'
    data = target / 'bench'
    frame = data / 'xt5.f32'
    width, height, cfa = (data / 'xt5.txt').read_text().split()
    env = dict(os.environ, CARGO_BUILD_JOBS='8', OMP_DYNAMIC='FALSE',
               PATH=str(BIN) + ';' + os.environ['PATH'])
    rust = args.engine != 'shipped'
    shipped = args.engine != 'rust'
    if shipped and any(mode.startswith('dual') for mode in modes):
        if hashlib.sha256(LIBRARY.read_bytes()).hexdigest() != LIBRARY_SHA256:
            raise ValueError('unexpected shipped libdarktable.dll')
        env['LX_CREF_DARKTABLE_DLL'] = str(LIBRARY)
    if rust:
        # An explicit target directory keeps the executable location independent
        # of the local Cargo target-dir setting.
        build = target / 'bench-build'
        subprocess.run(['cargo', 'build', '--offline', '--release', '--example', 'bench',
                        '--manifest-path', str(D.parent / 'Cargo.toml'),
                        '--target-dir', str(build)], check=True, env=env, timeout=600)
    for mode in modes:
        for n in args.threads:
            if rust:
                subprocess.run([str(build / 'release/examples/bench.exe'), mode], check=True,
                               env=dict(env, LX_THREADS=str(n)), timeout=600)
            if shipped and (n == 1 or not mode.startswith('fdc-')):
                subprocess.run([str(WORK / 'shipped.exe'), str(frame), width, height, cfa, '-',
                                mode, '--bench'], check=True, env=dict(env, OMP_NUM_THREADS=str(n)),
                               timeout=600)


if __name__ == '__main__':
    main()
