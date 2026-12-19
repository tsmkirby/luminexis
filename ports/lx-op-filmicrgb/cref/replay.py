"""Replay captured committed data and profile matrices with the rebuilt DLL."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

cref = Path(__file__).resolve().parent
root = cref.parents[2]
fixtures = root / 'ports/fixtures/filmicrgb'
build = root / 'spikes/s4_dt_build/build'
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build / 'bin') + ';' + os.environ['PATH'], OMP_NUM_THREADS='1')
profiles = {p['type_enum']: p for p in json.loads((fixtures.parent / 'work_profile_rec2020.json').read_text())['profiles'].values()}

def profile(kind):
    if kind < 0:
        return struct.pack('<i', -1) + bytes(128)
    p = profiles[kind]
    return struct.pack('<i', kind) + b''.join(
        b''.join(struct.pack('<4I', *(int(x['bits'], 16) for x in row), 0) for row in p[key]) + bytes(16)
        for key in ('matrix_in', 'matrix_out'))

def number(x):
    return struct.unpack('<f', struct.pack('<I', int(x['bits'],16)))[0] if isinstance(x,dict) else x

mode = os.environ.get("LX_CREF_MODE", "real")
failures = 0
for meta in sorted(fixtures.glob('*.json')):
    if len(sys.argv)>1 and sys.argv[1] not in meta.stem:
        continue
    v = json.loads(meta.read_text())
    w,h = v['w'],v['h']
    bw,bh = v.get('full_buffer_wh',[w,h])
    work = v.get('working_profile_enum',4)
    output = v.get('output_profile_enum',4)
    snapshot = struct.pack('<iiffiii',w,h,number(v.get('roi_scale',1)),number(v.get('iscale',1)),bw,bh,int(v.get('fast_pipe',False)))
    snapshot += bytes.fromhex(v['commit_data_hex']) + profile(4 if work==-1 else work) + profile(output)
    params = cref/(mode+'.params'); params.write_bytes(snapshot)
    dst = cref/(mode+'.out')
    subprocess.run([str(cref/'driver.exe'),str(cref/(mode+'.dll')),str(meta.with_suffix('.in.f32')),str(params),str(dst)],cwd=build,env=env,check=True)
    actual=dst.read_bytes(); expected=meta.with_suffix('.out.f32').read_bytes()
    exact=actual[:len(expected)]==expected
    if mode == "trace":
        (cref/(meta.stem+".trace.bin")).write_bytes(actual[len(expected):])
    failures+=not exact
    print(meta.stem, 'byte exact', exact, flush=True)
print('replay failures',failures,flush=True)

if failures: sys.exit(1)

