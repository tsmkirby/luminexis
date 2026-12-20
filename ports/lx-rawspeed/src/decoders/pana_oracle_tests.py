# SPDX-License-Identifier: LGPL-2.1-or-later
"""Build deterministic RW2 fixtures and compare both decoders at 1 and 8 workers.

Run from the repository root after building archive_dump and the release
compare_image example. All generated files go under target/p485/pana.
"""

import os
from pathlib import Path
import random
from struct import pack
import subprocess

root = Path.cwd()
target = root / 'ports/lx-rawspeed/target'
work = target / 'p485/pana'
out = work / 'synthetic'
out.mkdir(parents=True, exist_ok=True)
cases = []
rng = random.Random(487)

def shorts(*values):
    return pack('<' + 'H' * len(values), *values)

def longs(*values):
    return pack('<' + 'I' * len(values), *values)

def vector(values, encode):
    return shorts(len(values)) + encode(*values)

def raw(name, w, h, version, bps, payload, *, cfa=1, extra=None, old_wb=False,
        omit_offset=False, multiple_offsets=False, old_offset=0, model=b'DMC-LX7'):
    tags = {2: (3, shorts(w)), 3: (3, shorts(h)), 4: (3, shorts(1)),
            5: (3, shorts(1)), 6: (3, shorts(h)), 7: (3, shorts(w)),
            9: (3, shorts(cfa)), 0xa: (3, shorts(bps)), 0x17: (3, shorts(400)),
            0x1c: (3, shorts(10)), 0x1d: (3, shorts(20)), 0x1e: (3, shorts(30)),
            0x10f: (2, b'Panasonic\0'), 0x110: (2, model + b'\0')}
    for t, val in ([(0x11, 1024), (0x12, 768)] if old_wb else
                   [(0x24, 1000), (0x25, 512), (0x26, 850)]):
        tags[t] = (3, shorts(val))
    if not omit_offset:
        tag = 0x111 if version is None else 0x118
        tags[tag] = (4, longs(4096 + old_offset, 4096) if multiple_offsets else longs(4096 + old_offset))
    if version is not None:
        tags[0x2d] = (3, shorts(version))
    tags.update(extra or {})
    tags = {t: entry for t, entry in tags.items() if entry is not None}
    header = b'IIU\0' + longs(24) + bytes(16) + shorts(len(tags))
    data_start = len(header) + 12 * len(tags) + 4
    extra_data = b''
    for t, (kind, value) in sorted(tags.items()):
        count = len(value) // {2:1, 3:2, 4:4, 7:1}[kind]
        header += shorts(t, kind) + longs(count)
        if len(value) <= 4:
            header += value.ljust(4, b'\0')
        else:
            header += longs(data_start + len(extra_data))
            extra_data += value
    header += longs(0) + extra_data
    path = out / (name + '.rw2')
    path.write_bytes(header.ljust(4096, b'\0') + payload)
    cases.append(path)

def rotate_for_disk(data):
    block = 0x4000
    tail = block - 0x1ff8
    return b''.join(data[i+tail:i+block] + data[i:i+tail] for i in range(0,len(data),block))

v4 = bytes(16) + rng.randbytes(16 * 1028)
raw('v4-legacy-partial-block', 42, 343, None, 12, v4)
raw('v4-rotated-two-blocks', 42, 343, 4, 12, rotate_for_disk(v4.ljust(0x8000, b'\0')))
raw('v4-short', 28, 21, 4, 12, bytes(100))
raw('v4-invalid-width', 29, 21, 4, 12, bytes(0x4000))
for bps in (12, 14):
    pp = 128 // bps
    payload = rotate_for_disk(rng.randbytes(0x8000))
    raw(f'v5-{bps}-split-packet', pp * 3, 343, 5, bps, payload)
    raw(f'v5-{bps}-short', pp * 3, 343, 5, bps, payload[:-1])
    pp = 14 if bps == 12 else 11
    payload = bytes(16) + rng.randbytes(16 * 41)
    raw(f'v6-{bps}-predictors', pp * 3, 14, 6, bps, payload)
    raw(f'v6-{bps}-short', pp * 3, 14, 6, bps, payload[:-1])
payload = rng.randbytes(16 * 42)
raw('v7-14-packets', 27, 14, 7, 14, payload)
raw('v7-14-short', 27, 14, 7, 14, payload[:-1])
raw('v7-invalid-depth', 27, 14, 7, 12, payload)
raw('v6-invalid-depth', 27, 14, 6, 16, payload)
raw('v5-invalid-depth', 27, 14, 5, 16, payload)
raw('unknown-version', 27, 14, 9, 14, payload)
raw('legacy-unpacked', 21, 16, None, 12, rng.randbytes(21 * 16 * 2), cfa=3, old_wb=True)
raw('legacy-control', 20, 16, None, 12, rng.randbytes(32 * 16), cfa=4, old_wb=True)
raw('legacy-control-too-short', 20, 16, None, 12, rng.randbytes(31 * 16))
raw('legacy-control-odd-width', 21, 16, None, 12, rng.randbytes(33 * 16))
raw('legacy-invalid-offset', 20, 16, None, 12, bytes(50), old_offset=51)
raw('missing-strip-offset', 28, 21, 4, 12, bytes(16), omit_offset=True)
raw('multiple-offsets', 28, 21, 4, 12, bytes(16), multiple_offsets=True)
raw('missing-vendor-crop', 28, 21, 4, 12, bytes(0x4000), extra={7:None})
raw('invalid-cfa', 28, 21, 4, 12, bytes(0x4000), cfa=5)
raw('missing-cfa', 28, 21, 4, 12, bytes(0x4000), extra={9: None})
raw('unknown-camera', 28, 21, 4, 12, bytes(0x4000), model=b'UNKNOWN')
raw('camera-mode-missing', 28, 28, 4, 12, bytes(0x4000), model=b'DMC-L1')


def v8(name, bps, layout, patch=None, cfa=1, remaining=None):
    hcount, vcount = layout
    width, height = 4*hcount, 4*vcount
    count = hcount * vcount
    # Table uses 0 for no difference and 1 + sign bit for +/- 1.
    # Mixed signs, predictors at both clamping limits, and the short last word.
    tile = bytes([0x6a, 0x35, 0x8d, 0x01, 0x40]) if remaining is None else remaining
    payload = tile * count
    tags = {
        0x39: (7, vector([65536]*6, longs)), 0x3a: (7, vector([0]*6, longs)),
        0x3b: (3, shorts(65535)), 0x3c: (3, shorts(65535)), 0x3d: (3, shorts(1024)),
        0x3e: (3, shorts(1536)), 0x3f: (3, shorts(0)),
        0x40: (7, shorts(2, 1, 0, 1, 1)), 0x41: (7, vector([0,0], shorts)),
        0x42: (3, shorts(hcount)), 0x43: (3, shorts(vcount)),
        0x44: (7, vector([4096+i*len(tile) for i in range(count)], longs)),
        0x45: (7, vector([(y*4<<16)|x*4 for y in range(vcount) for x in range(hcount)], longs)),
        0x46: (7, vector([len(tile)*8]*count, longs)),
        0x47: (7, vector([4]*count, shorts)), 0x48: (7, vector([4]*count, shorts))}
    tags.update(patch or {})
    raw(name, width, height, 8, bps, payload, cfa=cfa, extra=tags)

v8('v8-12-horizontal', 12, (2,1))
v8('v8-14-vertical', 14, (1,2))
v8('v8-16-grid', 16, (2,2))
v8('v8-16-single', 16, (1,1))
for depth in sorted(set(range(17)) - {12, 14, 16}):
    v8(f'v8-depth-{depth:02}', depth, (1,1))
v8('v8-depth-default', 12, (1,1), {0xa: None})
v8('v8-invalid-depth', 17, (1,1))
v8('v8-invalid-cfa', 14, (1,1), cfa=2)
v8('v8-missing-lengths', 14, (1,1), {0x46:None})
v8('v8-insufficient-widths', 14, (2,1), {0x47:(7, vector([4],shorts))})
v8('v8-invalid-strip-offset',14,(1,1), {0x44:(7,vector([9000],longs))})
v8('v8-overlapping-tiles', 14, (2,1), {0x45:(7, vector([0,2],longs))})
v8('v8-odd-position', 14, (2,1), {0x45:(7, vector([0,3],longs))})
v8('v8-shift-down', 14, (1,1), {0x41:(7,vector([1,0],shorts))})
v8('v8-clip', 14, (1,1), {0x3b:(3,shorts(16383))})
v8('v8-gamma', 14, (1,1), {0x39:(7,vector([65535],longs))})
v8('v8-bad-table', 14, (1,1), {0x40:(7, shorts(2,1,2,1,1))})
v8('v8-overlapping-prefixes', 14, (1,1), {0x40:(7, shorts(3,1,0,2,0,1,1))})
v8('v8-warning-bad-code', 14, (1,1), {0x40:(7, shorts(1,1,1))}, remaining=bytes(4))
v8('v8-warning-short-word', 14, (1,1), remaining=bytes(2))
v8('v8-warning-overrun', 14, (1,1), {0x40:(7, shorts(2,1,1,16,0))}, remaining=bytes(4))

env = os.environ.copy()
env['PATH'] = 'C:/msys64/ucrt64/bin;' + env['PATH']
warnings = {
    'v8-warning-bad-code': (b'Decoding encountered an invalid value!', ()),
    'v8-warning-short-word': (b'Bit stream size is smaller than MaxProcessBytes', ()),
    'v8-warning-overrun': (b'Buffer overflow read in BitStreamer', (0, 4, 1, 5, 2, 6)),
}
for path in sorted(cases):
    baseline = None
    for workers in ('1', '8'):
        env['OMP_NUM_THREADS'] = workers
        archive = path.with_suffix(f'.{workers}.archive')
        rust = path.with_suffix(f'.{workers}.rust')
        subprocess.run([str(work.parent/'archive_dump.exe'), str(root/'ports/lx-rawspeed/data/cameras.xml'),
                        str(path), str(archive)], env=env, check=True, capture_output=True)
        check = subprocess.run([str(target/'release/examples/compare_image.exe'),
                                str(path), str(archive), str(rust)], env=env,
                               capture_output=True, text=True)
        a = archive.read_bytes()
        r = rust.read_bytes()
        if path.stem in warnings:
            # Native V8 catches entropy warnings in the strip and still
            # returns success. Unwritten native samples are heap contents.
            # Compare the entire header independently of those samples.
            a, archive_pixels = a.split(b'\n\n', 1)
            rust_header, rust_pixels = r.split(b'\n\n', 1)
            assert a == rust_header, (path, workers, check.stderr)
            encoded = a.split(b'\nerrors=', 1)[1].rstrip(b';')
            warning, decoded_indices = warnings[path.stem]
            assert bytes.fromhex(encoded.decode()).endswith(warning), path
            for index in range(len(rust_pixels) // 2):
                sample = slice(index * 2, index * 2 + 2)
                expected = archive_pixels[sample] if index in decoded_indices else bytes(2)
                assert rust_pixels[sample] == expected, (path, workers, index)
        else:
            assert check.returncode == 0, (path, workers, check.stderr)
            if b'status=error' in a:
                a = a.split(b'\nmessage=', 1)[0]
        if baseline is None:
            baseline = (a, r)
        else:
            assert (a, r) == baseline, (path, 'worker count')
            print(path.stem, 'match', flush=True)
