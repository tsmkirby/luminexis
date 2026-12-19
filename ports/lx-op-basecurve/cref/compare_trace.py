"""Compare trace-stage bit patterns in execution order."""
import struct
import sys
from pathlib import Path

def stages(path):
    with Path(path).open('rb') as f:
        while label := f.read(32):
            e,k,w,h = struct.unpack('<4i', f.read(16))
            pixels = f.read(w*h*16)
            assert len(pixels) == w*h*16
            yield (label.rstrip(b'\0').decode(),e,k,w,h), pixels

for (header,a),(other,b) in zip(stages(sys.argv[1]), stages(sys.argv[2]), strict=True):
    assert header == other
    if a == b:
        print(header,'exact')
        continue
    diffs = [(i//4,i%4,hex(x[0]),hex(y[0])) for i,(x,y) in enumerate(zip(struct.iter_unpack('<I',a),struct.iter_unpack('<I',b))) if x!=y]
    print(header,len(diffs),diffs[:8])
