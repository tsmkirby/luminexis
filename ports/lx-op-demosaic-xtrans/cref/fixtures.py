"""Generate synthetic inputs and shipped-worker outputs in target/cref/fixtures."""
import os
import pathlib
import struct
import subprocess
import hashlib
import sys
sys.dont_write_bytecode = True
from build_shipped import WORK, BIN

PATTERN = ('121101', '010212', '121101', '101121', '212010', '101121')
CASES = [('flat', 36, 36, 0, 0), ('gradient', 43, 37, 1, 2),
         ('edge', 37, 42, 2, 1), ('clipped', 48, 41, 4, 5),
         ('seam', 121, 113, 5, 3), ('multi', 219, 233, 3, 4)]
CASES += [(f'phase-{dy}-{dx}', 43, 37, dy, dx) for dy in range(6) for dx in range(6)]


def main():
    dest = WORK / 'fixtures'
    dest.mkdir(exist_ok=True)
    env = dict(os.environ, OMP_NUM_THREADS='8', OMP_DYNAMIC='FALSE', PATH=str(BIN)+';'+os.environ['PATH'])
    for name, w, h, dy, dx in CASES:
        p = ''.join(PATTERN[(y+dy)%6][(x+dx)%6] for y in range(6) for x in range(6))
        values = []
        for y in range(h):
            for x in range(w):
                c = int(p[(y%6)*6+x%6])
                v = 0.25 if name == 'flat' else (c+1)/16 + x/1024 + y/2048
                if name in ('edge', 'seam', 'multi') and 2*x-y>13:
                    v += 0.5
                if name == 'clipped' and w//4<x<3*w//4 and h//4<y<3*h//4:
                    v = 1.5
                values.append(v)
        inp, out = dest/(name+'.in.f32'), dest/(name+'.out.f32')
        inp.write_bytes(struct.pack('<'+'f'*len(values),*values))
        subprocess.run([str(WORK/'shipped.exe'), str(inp), str(w), str(h), p, str(out)], check=True, env=env, timeout=120)
        print(name, w, h, p, hashlib.sha256(out.read_bytes()).hexdigest())

if __name__ == '__main__':
    main()


