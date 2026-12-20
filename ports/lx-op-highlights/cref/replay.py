"""Replay full synthetic mosaics using the byte-identical highlights TU."""
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

cref = Path(__file__).resolve().parent
root = cref.parents[2]
build = root / 'spikes/s4_dt_build/build'
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build / 'bin') + ';' + os.environ['PATH'], OMP_NUM_THREADS=os.environ.get('OMP_NUM_THREADS','32'))
mode = int(sys.argv[1])
active = "--active" in sys.argv[2:]
patterns = [a for a in sys.argv[2:] if a != '--active']
failures = 0
count = 0
for meta in sorted((root / 'ports/fixtures/highlights').glob('*.json')):
    if patterns and not all(p in meta.stem for p in patterns):
        continue
    v = json.loads(re.sub(r'(:\s*)0x([0-9a-fA-F]+)', lambda m: m[1] + str(int(m[2],16)), meta.read_text()))
    if 'window' in v or 'commit_data_hex' not in v:
        continue
    data = bytes.fromhex(v['commit_data_hex'])
    if struct.unpack_from('<i',data)[0] != mode:
        continue
    inp = v['input']
    src = meta.with_suffix('.in.f32')
    expected = meta.with_suffix('.out.f32')
    if not src.exists() or not expected.exists():
        continue
    n = inp['width'] * inp['height']
    snapshot = struct.pack('<iifI',inp['width'],inp['height'],1.0,inp['filters'])
    snapshot += bytes(inp['xtrans'])
    for key in ['processed_maximum','temperature_coeffs']:
        snapshot += struct.pack('<4I',*(int(x['bits'],16) for x in inp[key]))
    snapshot += data
    params = cref/'replay.params'
    params.write_bytes(snapshot)
    dst = cref/'replay.out'
    if active:
        # Restore the synthetic sensor normalization for an additional live-path probe.
        raw = src.read_bytes()[:n*4]
        src = cref / (meta.stem + '.active.in.f32')
        src.write_bytes(b''.join(struct.pack('<f', x[0]*65535) for x in struct.iter_unpack('<f', raw)))
        dst = cref / (meta.stem + '.active.out.f32')
        if os.environ.get('LX_REPLAY_SUFFIX'):
            dst = cref / (meta.stem + '.active.' + os.environ['LX_REPLAY_SUFFIX'] + '.out.f32')
        if env['OMP_NUM_THREADS'] != '32':
            dst = cref / (meta.stem + '.active.' + env['OMP_NUM_THREADS'] + '.out.f32')
        oracle = dst
        if os.environ.get('LX_CREF_MODE','').startswith('trace'):
            dst = cref / (meta.stem + '.trace.out.f32')
        elif os.environ.get('LX_ORACLE_TRACE_DIR'):
            dst = cref / (meta.stem + '.iat.out.f32')
    result = subprocess.run([str(cref/'driver.exe'),str(cref/(os.environ.get('LX_CREF_MODE','highlights')+'.dll')),str(src),str(params),str(dst)],cwd=build,env=env,timeout=120)
    count += 1
    if result.returncode:
        print(meta.stem,'driver exit',result.returncode,flush=True)
        failures += 1
        continue
    actual = dst.read_bytes()
    want = expected.read_bytes()[:n*4]
    assert len(actual) == len(want)
    if active:
        if os.environ.get('LX_CREF_MODE','').startswith('trace') or os.environ.get('LX_ORACLE_TRACE_DIR'):
            assert actual == oracle.read_bytes()
        changed = sum(a != b for a,b in zip(struct.iter_unpack('<I',actual),struct.iter_unpack('<I',src.read_bytes())))
        print(meta.stem, 'active probe changed lanes', changed, '/', n, flush=True)
        failures += not changed
        continue
    bad = sum(a != b for a,b in zip(struct.iter_unpack('<I',actual),struct.iter_unpack('<I',want)))
    print(meta.stem, 'differing lanes',bad,'/',n,flush=True)
    failures += bool(bad)
print(count,'cases,',failures,'failures',flush=True)
sys.exit(bool(failures) or not count)
