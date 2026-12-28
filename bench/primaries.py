"""Regenerate the small primaries fixture with the installed s4 darktable-cli."""
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

from make_xmp import f, make_xmp

cli = Path(sys.argv[1]).resolve()
chart = [(1,0,0), (0,1,0), (0,0,1), (.18,.18,.18), (.7,.3,.1),
         (.15,.51,.08), (.92,.1,.65), (.16,.22,.89)]
cases = [[0]*6] + [[v if i == j else 0 for i in range(6)]
                   for j in range(6) for v in (-100,100)]
cases += [[100 if mask >> i & 1 else -100 for i in range(6)]
          for mask in range(0,64,5)]
cases += [[23,-47,68,32,-75,11]]
rows = []
with tempfile.TemporaryDirectory(dir=os.environ['CARGO_TARGET_DIR']) as tmp:
    root = Path(tmp)
    env = dict(os.environ, TEMP=tmp, TMP=tmp, TMPDIR=tmp)
    (root/'chart.pfm').write_bytes(b'PF\n32 32\n-1.0\n' +
        b''.join(struct.pack('<3f', *p) for p in chart)*128)
    for sliders in cases:
        params = [math.radians(12)*x/100 if i%2 == 0 else 1+x/250
                  for i,x in enumerate(sliders)]
        make_xmp(root/'edit.xmp', [('primaries',1,f(0,0,*params))])
        log = subprocess.check_output([cli,'chart.pfm','edit.xmp','out.tif','--core',
            '--disable-opencl','--configdir',root/'config','--cachedir',root/'cache',
            '--dump-pipe','primaries'],cwd=root,env=env,stderr=subprocess.STDOUT,
            timeout=90).decode(errors='replace')
        files = re.findall(r'\[dt_dump_pipe_pfm\]\s+(.+?primaries_cpu_(?:in|out)_C.pfm)',log)
        assert len(files)==2,log
        def pixels(path):
            data = Path(path).read_bytes().split(b'\n',3)[3]
            return struct.unpack('<24I',data[:96])
        src,dst = map(pixels,files)
        if not rows:
            rows.append(' '.join('%08x'%x for x in src))
        assert rows[0] == ' '.join('%08x'%x for x in src)
        rows.append(' '.join(map(str,sliders))+' '+' '.join('%08x'%x for x in dst))
        (root/'out.tif').unlink()
Path(__file__).resolve().parents[1].joinpath('ports/lx-op-sigmoid/tests/primaries.txt').write_text(
    '\n'.join(rows)+'\n',encoding='ascii')
