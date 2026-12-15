import struct, subprocess, os, re, json
FIX = r'C:\Dev\LUMINEXIS\ports\fixtures\demosaic'
D = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd\cref'
RUST = os.path.join(D, 'dump_ieee.exe')

def f32(p):
    b = open(p, 'rb').read()
    return struct.unpack('<%df' % (len(b)//4), b)

def meta(p):
    return json.loads(re.sub(r'(?<=[\[:,])\s*0x([0-9a-fA-F]+)', r' "\1"', open(p).read()))

def fc(filters, row, col):
    return (filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3

names = ['synthetic__rcd-near-black-and-procmax_RGGB_c0000_pm0_demosaicing_method_5',
         'synthetic__rcd-edges-and-fine-detail_RGGB_c1135_demosaicing_method_5',
         'synthetic__rcd-coloured-highlight-edges_RGGB_c0000_demosaicing_method_5',
         'synthetic__rcd-optional-pipeline_RGGB_c0000_demosaicing_method_5']
for n in names:
    p = os.path.join(FIX, n)
    j = meta(p + '.json')
    w, h = j['input']['width'], j['input']['height']
    filters = int(j['input']['filters'], 16) if isinstance(j['input']['filters'], str) else j['input']['filters']
    pm = [x['v'] for x in j['input']['processed_maximum']]
    scaler = max(1.0, max(pm[:3]))
    want = f32(p + '.out.f32')
    src = f32(p + '.in.f32')
    o = p + '.tmp.f32'
    subprocess.run([RUST, p + '.in.f32', str(w), str(h), hex(filters), repr(scaler), o], check=True, capture_output=True)
    got = f32(o)
    os.unlink(o)
    # Sampled lanes only, using the full four-lane buffer.
    sb = tn = 0
    for px in range(w * h):
        y, x = divmod(px, w)
        lane = fc(filters, y, x)
        k = px * 4 + lane
        if k >= len(want):
            break
        tn += 1
        if struct.pack('<f', want[k]) != struct.pack('<f', got[k]):
            sb += 1
    # Also: how many sampled lanes equal the input exactly (the copy law)?
    copy_bad = 0
    for px in range(w * h):
        y, x = divmod(px, w)
        lane = fc(filters, y, x)
        k = px * 4 + lane
        if k >= len(want):
            break
        expect = max(0.0, src[px] / scaler) * scaler
        if struct.pack('<f', want[k]) != struct.pack('<f', expect):
            copy_bad += 1
    print('%-56s sampled lanes %d/%d differ; capture vs scaler-law %d bad' % (n[:56], sb, tn, copy_bad))
