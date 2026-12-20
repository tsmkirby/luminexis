"""Capture darktable module CPU process callbacks and exact lcms2 control calls headless.
Run from worktree root using C:/msys64/ucrt64/bin/python.exe.
"""
import ctypes as C
import os
from pathlib import Path
import struct
import json
import time
import hashlib

ROOT = Path(__file__).resolve().parents[2]
BIN = ROOT / 'luminexis/runtime/darktable/bin'
os.add_dll_directory(str(BIN))
dll = C.CDLL(str(BIN / 'liblcms2-2.dll'))
OUT = ROOT / 'bench/p469_icc/lcms2-fixtures'
OUT.mkdir(exist_ok=True)
P, U, D = C.c_void_p, C.c_uint32, C.c_double

def bind(name, result, *args):
    f = getattr(dll, name)
    f.restype, f.argtypes = result, args
    return f

version = bind('cmsGetEncodedCMMversion', C.c_int)
assert version() == 2200
open_profile = bind('cmsOpenProfileFromMem', P, P, U)
close = bind('cmsCloseProfile', C.c_int, P)
save = bind('cmsSaveProfileToMem', C.c_int, P, P, C.POINTER(U))
xyz_profile = bind('cmsCreateXYZProfile', P)
lab_profile = bind('cmsCreateLab4Profile', P, P)
d50 = bind('cmsD50_xyY', P)
create = bind('cmsCreateTransform', P, P, U, P, U, U, U)
proofing = bind('cmsCreateProofingTransform', P, P, U, P, U, P, U, U, U)
apply = bind('cmsDoTransform', None, P, P, P, U)
delete = bind('cmsDeleteTransform', None, P)
placeholder = bind('cmsCreateProfilePlaceholder', P, P)
set_version = bind('cmsSetProfileVersion', None, P, D)
set_class = bind('cmsSetDeviceClass', None, P, U)
set_space = bind('cmsSetColorSpace', None, P, U)
set_pcs = bind('cmsSetPCS', None, P, U)
write_tag = bind('cmsWriteTag', C.c_int, P, U, P)
gamma = bind('cmsBuildGamma', P, P, D)
tabulated = bind('cmsBuildTabulatedToneCurve16', P, P, U, P)
rgb_profile = bind('cmsCreateRGBProfile', P, P, P, P)
free_curve = bind('cmsFreeToneCurve', None, P)
pipeline = bind('cmsPipelineAlloc', P, P, U, U)
free_pipeline = bind('cmsPipelineFree', None, P)
curves = bind('cmsStageAllocToneCurves', P, P, U, P)
clut = bind('cmsStageAllocCLut16bit', P, P, U, U, U, P)
insert = bind('cmsPipelineInsertStage', C.c_int, P, U, P)

RGBA, LABA, XYZA = 4456604, 4849820, (1<<22)|(9<<16)|(1<<7)|(3<<3)|4
SOFT, BPC, NOCACHE, GAMUT = 0x4000, 0x2000, 0x40, 0x1000

# Headless module process() oracle. These offsets were checked against the shipped
# DLL disassembly; the digests pin this deliberately build-specific layout.
PLUGINS = BIN.parent / 'lib/darktable/plugins'
for path, digest in [(BIN / 'libdarktable.dll', 'ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456'),
    (PLUGINS / 'libcolorin.dll', 'cf76acf570033bc54e7d191464a8c886ba93550125a37787b158a47a02bec145'),
    (PLUGINS / 'libcolorout.dll', 'cad4f13216e4b7b05de26cfc119a6100a005203b03544c020f6b17fa151aa3d4')]:
    assert hashlib.sha256(path.read_bytes()).hexdigest() == digest, path
C.windll.kernel32.SetErrorMode(3)
core = C.CDLL(str(BIN / 'libdarktable.dll'))
threads = C.c_int.from_address(C.addressof(C.c_int.in_dll(core, 'darktable')) + 4)
gomp = C.CDLL(str(BIN / 'libgomp-1.dll'))
gomp.omp_set_num_threads.argtypes = [C.c_int]
gomp.omp_set_dynamic.argtypes = [C.c_int]
gomp.omp_set_dynamic(0)
modules = {direction: C.CDLL(str(PLUGINS / f'libcolor{direction}.dll')) for direction in ['in', 'out']}
for module in modules.values():
    module.process.argtypes = [P] * 6
    module.process.restype = None

class Aligned:
    def __init__(self, n):
        self.storage = C.create_string_buffer(n + 63)
        self.address = (C.addressof(self.storage) + 63) & ~63
        self.n = n
    def put(self, offset, fmt, *values):
        data = struct.pack('<' + fmt, *values)
        assert offset + len(data) <= self.n
        C.memmove(self.address + offset, data, len(data))
    def bytes(self):
        return C.string_at(self.address, self.n)

def module_pixels(direction, transform, values, flags, second=None, blue=False, corr=None):
    piece = Aligned(0x1000)
    data = Aligned(0xc0600)
    module = Aligned(0x1000)
    dev = Aligned(0x1000)
    pipe = Aligned(0x1000)
    piece.put(0x84, 'I', 4)
    piece.put(0x10, 'Q', data.address)
    piece.put(0x08, 'Q', pipe.address)
    module.put(0x2a8, 'Q', dev.address)
    data.put(0xc0040, 'I', 0x7fc00000)
    if direction == 'out':
        data.put(0, 'ii', 0, 2 if flags & GAMUT else (1 if flags & SOFT else 0))
        data.put(0xc0080, 'Q', transform)
    else:
        data.put(0xc0124, 'I', int(blue))
        if blue:
            pipe.put(0x240 + 0x594, 'I', 0x40)
        if corr:
            dev.put(0x950, '4d', *corr)
            dev.put(0x970, '4d', 1, 1, 1, 1)
            dev.put(0x990, 'I', 1)
            pipe.put(0x110, '4f', 1, 1, 1, 1)
        if second:
            data.put(0x10, 'Q', 1)  # nrgb non-null: the process only tests it
            data.put(0x20, 'Q', transform)
            data.put(0x28, 'Q', second)
        else:
            data.put(0x18, 'Q', transform)
    source = Aligned(4 * len(values))
    source.put(0, f'{len(values)}f', *values)
    dest = Aligned(4 * len(values))
    roi = Aligned(20)
    n = len(values) // 4
    assert n % 17 == 0
    roi.put(0, 'iiiif', 0, 0, 17, n//17, 1.0)
    results = []
    times = []
    for count in [1, 8]:
        threads.value = count
        gomp.omp_set_num_threads(count)
        durations = []
        for _ in range(5):
            start = time.perf_counter_ns()
            modules[direction].process(module.address, piece.address, source.address,
                dest.address, roi.address, roi.address)
            durations.append(time.perf_counter_ns() - start)
        results.append(dest.bytes())
        times.append(min(durations))
    assert results[0] == results[1], 'darktable thread invariance'
    return results[0], times


def sig(name):
    return int.from_bytes(name.encode('ascii'), 'big')

def serialize(p):
    n = U()
    assert save(p, None, C.byref(n))
    data = C.create_string_buffer(n.value)
    assert save(p, data, C.byref(n))
    return data.raw[:n.value]

def reopen(data):
    p = open_profile(data, len(data))
    assert p
    return p

def synthetic(v):
    p = placeholder(None)
    assert p
    set_version(p, v)
    set_class(p, sig('prtr'))
    set_space(p, sig('RGB '))
    set_pcs(p, sig('Lab '))
    white = (D * 3)(0.9642, 1, 0.8249)
    assert write_tag(p, sig('wtpt'), white)
    curve = gamma(None, 1)
    three = (P * 3)(curve, curve, curve)
    for tag in ['A2B0', 'B2A0']:
        samples = []
        for r in range(2):
            for g in range(2):
                for b in range(2):
                    samples += [8192 + 8192*(r+g+b) + 4096*r*g, 32768+4096*(r-g), 32768+4096*(b-g)]
        grid = (C.c_uint16 * len(samples))(*samples)
        pipe = pipeline(None, 3, 3)
        for stage in [curves(None, 3, three), clut(None, 2, 3, 3, grid), curves(None, 3, three)]:
            assert stage and insert(pipe, 1, stage)
        assert write_tag(p, sig(tag), pipe)
        free_pipeline(pipe)
    free_curve(curve)
    data = bytearray(serialize(p))
    close(p)
    # Deterministic creation date; the profile ID is zero in these generated profiles.
    data[24:36] = struct.pack('>6H', 2026, 12, 20, 0, 0, 0)
    return bytes(data)

def lifted_black_profile():
    # Nonzero device black makes relative-colorimetric BPC observable.
    white = (D * 3)(0.31271, 0.32902, 1)
    primaries = (D * 9)(0.64, 0.33, 1, 0.30, 0.60, 1, 0.15, 0.06, 1)
    table = (C.c_uint16 * 256)(*[round((0.04 + 0.96 * i / 255) * 65535) for i in range(256)])
    curve = tabulated(None, len(table), table)
    three = (P * 3)(curve, curve, curve)
    profile = rgb_profile(white, primaries, three)
    assert profile
    set_version(profile, 2.4)
    data = bytearray(serialize(profile))
    close(profile)
    free_curve(curve)
    data[24:36] = struct.pack('>6H', 2026, 12, 20, 0, 0, 0)
    return bytes(data)

fixture = ROOT / 'ports/fixtures/colorout'
profiles = {'v2': synthetic(2.1), 'v4': synthetic(4.3),
            'srgb': (fixture / 'builtins-t1i0-lcms.profile.icc').read_bytes(),
            'proof': (fixture / 'p434-proof-narrow.icc').read_bytes(),
            'adobe': (fixture / 'builtins-t2i0-lcms.profile.icc').read_bytes(),
            'rec2020': (fixture / 'builtins-t4i0-lcms.profile.icc').read_bytes(),
            'lifted': lifted_black_profile()}
xyz = xyz_profile()
profiles['xyz'] = serialize(xyz)
close(xyz)
for name, data in profiles.items():
    (OUT / f'{name}.icc').write_bytes(data)

rgb = [x for r in range(17) for g in range(17) for b in range(17) for x in (r/16,g/16,b/16,0.75)]
lab = [x for r in range(17) for g in range(17) for b in range(17) for x in (r*100/16,g*16-128,b*16-128,0.75)]
for name, values in [('rgb', rgb), ('lab', lab)]:
    (OUT / f'{name}.f32').write_bytes(struct.pack(f'<{len(values)}f', *values))

cases = []
L = lab_profile(d50())

def capture(name, profile, direction, intent, flags=0, proof=None, norm=None, blue=False, corr=None, post_only=False):
    p = reopen(profiles[profile])
    q = reopen(profiles[proof]) if proof else None
    if q:
        data = serialize(q)
        close(q)
        q = reopen(data)
    second = None
    normalized = None
    fmt = XYZA if profile == 'xyz' else RGBA
    if direction == 'in':
        if norm:
            normalized = reopen(profiles[norm])
            transform = create(p, fmt, normalized, RGBA, intent, flags)
            second = create(normalized, RGBA, L, LABA, intent, flags)
            assert second
        else:
            transform = create(p, fmt, L, LABA, intent, flags)
        values = rgb
    else:
        transform = proofing(L, LABA, p, fmt, q, intent, 1, flags)
        values = lab
    assert transform, name
    source = (C.c_float * len(values))(*values)
    dest = (C.c_float * len(values))()
    timings = []
    for _ in range(5):
        start = time.perf_counter_ns()
        apply(transform, source, dest, len(values)//4)
        if flags & GAMUT or post_only:
            for i in range(0, len(values), 4):
                if min(dest[i:i+3]) < 0:
                    dest[i:i+4] = [0,1,1,0]
        timings.append(time.perf_counter_ns() - start)
    if flags in (BPC, SOFT|NOCACHE):  # Explicit BPC controls, outside colorout mode selection.
        captured, module_ns = bytes(dest), None
    else:
        captured, module_ns = module_pixels(direction, transform, values, flags | (GAMUT if post_only else 0), second, blue, corr)
        if not (norm or blue or corr):
            assert captured == bytes(dest), name
    (OUT / f'{name}.f32').write_bytes(captured)
    cases.append(dict(name=name, profile=profile, direction=direction, intent=intent, flags=flags, proof=proof, norm=norm, blue=blue, corr=corr, post_only=post_only, dll_ns=min(timings), module_ns=module_ns))
    delete(transform)
    if second: delete(second)
    if normalized: close(normalized)
    close(p)
    if q: close(q)

for profile in ['v2', 'v4', 'srgb', 'adobe', 'rec2020', 'lifted']:
    for intent in range(4):
        for direction in ['in', 'out']:
            capture(f'{profile}-{direction}-{intent}', profile, direction, intent)
        capture(f'{profile}-bpc-{intent}', profile, 'out', intent, BPC)
        capture(f'{profile}-proof-no-bpc-{intent}', profile, 'out', intent, SOFT|NOCACHE, 'proof')
        for mode, flags in [('proof', SOFT|BPC|NOCACHE), ('gamut', SOFT|BPC|NOCACHE|GAMUT)]:
            capture(f'{profile}-{mode}-{intent}', profile, 'out', intent, flags, 'proof')
for profile in ['v2', 'v4']:
    capture(f'{profile}-normalized', profile, 'in', 0, norm='rec2020')
    capture(f'{profile}-blue', profile, 'in', 0, blue=True)
    capture(f'{profile}-blue-normalized', profile, 'in', 0, norm='rec2020', blue=True)
    capture(f'{profile}-late-correction', profile, 'in', 0, corr=[1.125, 0.75, 1.25, 1])
capture('rec2020-gamut-no-proof', 'rec2020', 'out', 0, post_only=True)
for direction in ['in', 'out']:
    capture(f'xyz-{direction}', 'xyz', direction, 0)
close(L)
(OUT / 'cases.json').write_text(json.dumps(cases, indent=2) + '\n')
print(f'Captured {len(cases)} DLL cases, {len(rgb)//4} pixels each')
