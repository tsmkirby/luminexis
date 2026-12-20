"""Generate real crop and oracle with the isolated kernel, no darktable GUI."""
import os
import sys
import pathlib
import subprocess
import hashlib
sys.dont_write_bytecode = True
from build_shipped import WORK, BIN, D
RAW = pathlib.Path('C:/Dev/LUMINEXIS_data/corpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF')

def main():
    dest = WORK / 'fixtures'
    dest.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_BUILD_JOBS='8', LX_THREADS='8', OMP_NUM_THREADS='8', OMP_DYNAMIC='FALSE', PATH=str(BIN)+';'+os.environ['PATH'])
    inp, out = dest/'xt5.in.f32', dest/'xt5.out.f32'
    p = subprocess.run(['cargo','run','--offline','--release','--manifest-path',str(D/'rawcrop/Cargo.toml'),'--',str(RAW),str(inp)], check=True, env=env, stdout=subprocess.PIPE, text=True, timeout=600)
    w,h,phase = p.stdout.strip().split()
    assert (w,h,phase) == ('128','128','102120211011011211120102011211211011')
    subprocess.run([str(WORK/'shipped.exe'),str(inp),w,h,phase,str(out)], check=True, env=env, timeout=120)
    for f in (inp,out):
        print(f.name,hashlib.sha256(f.read_bytes()).hexdigest())

if __name__ == '__main__':
    main()
