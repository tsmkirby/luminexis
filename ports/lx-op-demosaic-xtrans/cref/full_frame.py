"""Decode the full X-T5 mosaic and record dimensions, CFA phase and digest."""
import hashlib
import os
import subprocess
import sys

sys.dont_write_bytecode = True
from real_fixture import RAW
from build_shipped import D


def main():
    dest = D.parent / 'target' / 'bench'
    dest.mkdir(parents=True, exist_ok=True)
    mosaic = dest / 'xt5.f32'
    env = dict(os.environ, CARGO_BUILD_JOBS='8')
    before = hashlib.sha256(RAW.read_bytes()).hexdigest()
    result = subprocess.run(
        ['cargo', 'run', '--offline', '--release', '--manifest-path',
         str(D / 'rawcrop/Cargo.toml'), '--', str(RAW), str(mosaic), '--full'],
        check=True, env=env, stdout=subprocess.PIPE, text=True, timeout=600,
    )
    width, height, cfa = result.stdout.split()
    assert (width, height) == ('7872', '5196')
    assert len(cfa) == 36 and set(cfa) == set('012')
    assert mosaic.stat().st_size == int(width) * int(height) * 4
    assert hashlib.sha256(RAW.read_bytes()).hexdigest() == before
    (dest / 'xt5.txt').write_text(f'{width} {height} {cfa}\n', encoding='ascii')
    digest = hashlib.sha256(mosaic.read_bytes()).hexdigest()
    (dest / 'xt5.sha256').write_text(f'{digest}  {mosaic.name}\n', encoding='ascii')
    print(f'{width}×{height} CFA {cfa}, SHA-256 {digest}')


if __name__ == '__main__':
    main()
