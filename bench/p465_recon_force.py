import sys, struct, shutil, pathlib, statistics
import importlib.util
spec = importlib.util.spec_from_file_location('h', 'C:/Dev/LUMINEXIS/bench/p465_filmic.py')
src = open('C:/Dev/LUMINEXIS/bench/p465_filmic.py').read().split('make_xmp(dt_bench.XMP / OFF')[0]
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
    if self.suffix == '.tif' and self.name.endswith('_0.tif'): shutil.copyfile(self, dt_bench.OUT.parent / ('keep-' + self.name))
    return _u(self, *a, **k)
pathlib.Path.unlink = unlink
for ocl in (False, True):
    for r in (0, 1):
        t = []
        for rep in range(4):
            rec = dt_bench.run_once('leica', f'p465f-{r}-{int(ocl)}', f'p465f_{r}.xmp', 0, ocl, rep)
            t.append(rec['modules'].get('filmicrgb', [None])[0])
        print('opencl' if ocl else 'cpu', 'recon', r, 'runs s', t, 'p50(last3)', statistics.median(t[1:]))
