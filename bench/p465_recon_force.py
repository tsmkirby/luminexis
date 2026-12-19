import sys, struct, shutil, pathlib, statistics
sys.path.insert(0, r'C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/'); sys.path.insert(0, 'C:/Dev/LUMINEXIS/bench')
import importlib.util
spec = importlib.util.spec_from_file_location('h', r'C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/p465_filmic.py')
src = open(r'C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/p465_filmic.py').read().split('make_xmp(dt_bench.XMP / OFF')[0]
ns = {}; exec(src, ns)
FIELDS, make_xmp, dt_bench = ns['FIELDS'], ns['make_xmp'], ns['dt_bench']
def blob(recon, thr):
    vals = {n: v for n, _, v in FIELDS}; vals['enable_highlight_reconstruction'] = recon; vals['reconstruct_threshold'] = thr
    return b''.join(struct.pack('<' + ('f' if k == 'f' else 'i'), vals[n]) for n, k, _ in FIELDS).hex()
THR = float(sys.argv[1])
for r in (0, 1):
    make_xmp(dt_bench.XMP / f'p465f_{r}.xmp', [('filmicrgb', 6, blob(r, THR))])
_u = pathlib.Path.unlink
def unlink(self, *a, **k):
    if self.suffix == '.tif' and self.name.endswith('_0.tif'): shutil.copyfile(self, r'C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/' + self.name)
    return _u(self, *a, **k)
pathlib.Path.unlink = unlink
for ocl in (False, True):
    for r in (0, 1):
        t = []
        for rep in range(4):
            rec = dt_bench.run_once('leica', f'p465f-{r}-{int(ocl)}', f'p465f_{r}.xmp', 0, ocl, rep)
            t.append(rec['modules'].get('filmicrgb', [None])[0])
        print('opencl' if ocl else 'cpu', 'recon', r, 'runs s', t, 'p50(last3)', statistics.median(t[1:]))
