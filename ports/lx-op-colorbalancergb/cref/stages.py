# Independently evaluate the first stages exactly as lowered in real.gimple.
import struct
from pathlib import Path
def f(x): return struct.unpack('<f',struct.pack('<f',x))[0]
def mul(a,b): return f(a*b)
def add(a,b): return f(a+b)
def div(a,b): return f(a/b)
def dot(a,b): return add(add(mul(a[0],b[0]),mul(a[1],b[1])),mul(a[2],b[2]))
def matmul(a,b): return [[dot(row,col) for col in zip(*b)] for row in a]
def mat(x): return [[f(y) for y in row] for row in x]
cat=mat([[.989466254,-.0400304626,.0440530317],[-.00540518733,1.00666069,-.00175551955],[-.000403920992,.0150768030,1.30210211]])
lmsm=mat([[.257085,.859943,-.031061],[-.394427,1.1758,.106423],[.064856,-.07625,.559067]])
grade=mat([[1.08771930,-.66666667,.02061856],[-.0877193,1.66666667,-.05154639],[0,0,1.03092784]])
fixtures=Path(__file__).resolve().parents[3]/'ports/fixtures/colorbalancergb/p462'
for name,pixel in [('all-wheels-and-zones',729),('ucs-saturation-limits',11),('ucs-rec709-gamut',12),('white-ev-low',12),('jz-rec709-gamut',12),('jz-saturation-limits',12),('jz-signed-hdr-alpha',12)]:
    case=fixtures/name
    p=(case/'piece.bin').read_bytes()
    profile=[struct.unpack_from('<3f',p,2268+16*r) for r in range(3)]
    matrix=matmul(lmsm,matmul(cat,profile))
    rgb=[max(x,0) for x in struct.unpack_from('<3f',(case/'in.f32').read_bytes(),pixel*16)]
    lms=[dot(row,rgb) for row in matrix]
    a=add(add(lms[0],lms[1]),lms[2])
    y=add(mul(f(.68990272),lms[0]),mul(f(.34832189),lms[1]))
    old=[div(x,a) for x in lms]
    new=[mul(x,div(1,a)) for x in lms]
    yrg=lambda v:[y]+[dot(row,v) for row in grade[:2]]
    bits=lambda v:' '.join(struct.pack('>f',x).hex() for x in v)
    print(name,'LMS',bits(lms),'division norm',bits(old),'recip norm',bits(new),'division Yrg',bits(yrg(old)),'recip Yrg',bits(yrg(new)))
