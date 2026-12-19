"""Replay fixture inputs with the exact rebuilt basecurve TU."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

cref = Path(__file__).resolve().parent
root = cref.parents[2]
fixtures = root / 'ports/fixtures/basecurve'
build = root / 'spikes/s4_dt_build/build'
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build / 'bin') + ';' + os.environ['PATH'], OMP_NUM_THREADS=os.environ.get('OMP_NUM_THREADS','32'))
profiles = {p['type_enum']: p for p in json.loads((fixtures.parent / 'work_profile_rec2020.json').read_text())['profiles'].values()}
matrix = b''.join(struct.pack('<4I', *(int(x['bits'],16) for x in row), 0) for row in profiles[4]['matrix_in']) + bytes(16)

def number(x):
    return struct.unpack('<f', struct.pack('<I', int(x['bits'],16)))[0] if isinstance(x,dict) else x

mode = os.environ.get('LX_CREF_MODE', 'real')
failures = 0
for meta in sorted(fixtures.glob('*.json')):
    if len(sys.argv)>1 and sys.argv[1] not in meta.stem:
        continue
    v = json.loads(meta.read_text())
    snapshot = struct.pack('<iiff',v['w'],v['h'],number(v['roi_scale']),number(v['iscale']))
    head, tail = v['commit_data_hex'].split('|')
    snapshot += bytes.fromhex(head) + meta.with_suffix('.lut.f32').read_bytes() + bytes.fromhex(tail) + matrix
    params = cref/(mode+'.params'); params.write_bytes(snapshot)
    dst = cref/(mode+'.out')
    result = subprocess.run([str(cref/'driver.exe'),str(cref/(mode+'.dll')),str(meta.with_suffix('.in.f32')),str(params),str(dst)],cwd=build,env=env)
    if result.returncode:
        print(meta.stem, 'driver exit',result.returncode,flush=True)
        failures += 1
        continue
    actual=dst.read_bytes(); expected=meta.with_suffix('.out.f32').read_bytes()
    assert len(actual) == len(expected)
    if meta.stem == 'synthetic__duplicate-node-diagnostic':
        # CurveDataSample rejects equal knots before writing the LUT.
        # The captured output and separately captured commit data need not agree.
        exact = all(actual[i:i+4] == expected[i:i+4] for i in range(12,len(expected),16))
        print(meta.stem, 'undefined RGB; alpha byte exact', exact, flush=True)
    else:
        exact=actual==expected
        print(meta.stem, 'byte exact', exact, flush=True)
    failures+=not exact
print('replay failures',failures,flush=True)
if failures: sys.exit(1)
