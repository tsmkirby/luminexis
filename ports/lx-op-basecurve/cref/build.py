"""Rebuild the exact shipped basecurve translation unit and expose GCC lowering."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[3]
cref = Path(__file__).resolve().parent
build = root / 'spikes/s4_dt_build/build'
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build / 'bin') + ';' + os.environ['PATH'])
entry = next(e for e in json.loads((build / 'compile_commands.json').read_text())
             if e['file'].endswith('/introspection_basecurve.c'))
args = entry['command'].split()
obj = cref / 'real.obj'
args[args.index('-o') + 1] = str(obj)

def run(args):
    subprocess.run([str(a) for a in args], cwd=build, env=env, check=True)

run(args + ['-fdump-tree-optimized=' + str(cref / 'real.gimple')])
for source, label in [(entry['output'], 'shipped'), (obj, 'real')]:
    section = cref / (label + '.text')
    run([r'C:\msys64\ucrt64\bin\objcopy.exe', '-O', 'binary', '-j', '.text', source, section])
    data = section.read_bytes()
    print(label, len(data), hashlib.sha256(data).hexdigest(), flush=True)
assert (cref / 'real.text').read_bytes() == (cref / 'shipped.text').read_bytes()
lines = (build / 'build.ninja').read_text().splitlines()
idx = next(i for i, line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libbasecurve.dll:'))
libs = next(line.split(' = ', 1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0], '-shared', '-o', cref / 'real.dll', obj] + libs)

flags = [a for a in args[:args.index('-include')] if a not in ('-Werror', '-Wfatal-errors')]
run(flags + [cref / 'driver.c', '-o', cref / 'driver.exe', '-lintl', '-lglib-2.0'])

# Instrument only completed stages, preserving the OpenMP loop bodies.
source = root / 'spikes/s4_dt_build/src/src/iop/basecurve.c'
s = source.read_text(encoding='utf-8')
start = s.index('static inline void apply_legacy_curve(')
s = s[:start] + '''static size_t trace_pixel = (size_t)-1;
static int trace_exposure;
static __attribute__((noinline)) void trace_stage(const char *name, int e, int k,
    const float *pixels, int w, int h)
{
  const char *path = getenv("LX_TRACE_FILE");
  if(!path) return;
  FILE *f = fopen(path, "ab");
  if(!f) abort();
  char label[32] = {0};
  snprintf(label, sizeof(label), "%s", name);
  const int header[] = {e,k,w,h};
  fwrite(label, 1, sizeof(label), f);
  fwrite(header, sizeof(int), 4, f);
  fwrite(pixels, sizeof(float), (size_t)4*w*h, f);
  fclose(f);
}
''' + s[start:]
# The selected norm/LUT sample is inside the actual curve loop. The trace
# build is independently gated because this instrumentation can change lowering.
start = s.index('static inline void apply_curve(')
end = s.index('static inline void compute_features(', start)
curve = s[start:end]
curve = curve.replace('DT_OMP_FOR()', 'DT_OMP_FOR(shared(trace_pixel, trace_exposure))', 1)
curve = curve.replace('    float ratio = 1.f;', '    float ratio = 1.f, curve_sample = 0.f;', 1)
curve = curve.replace('      ratio = mul * curve_lum / lum;', '      curve_sample = curve_lum;\n      ratio = mul * curve_lum / lum;', 1)
curve = curve.replace('    for(size_t c = 0; c < 3; c++)', '''    if(k / 4 == trace_pixel)
    {
      const float values[4] = {lum, curve_sample, ratio, mul};
      trace_stage("norm_curve", trace_exposure, 0, values, 1, 1);
    }
    for(size_t c = 0; c < 3; c++)''', 1)
s = s[:start] + curve + s[end:]
start = s.index('void process_fusion(')
end = s.index('void process_lut(', start)
body = s[start:end]
def tap(marker, addition):
    global body
    assert body.count(marker) == 1, marker
    body = body.replace(marker, marker + '\n' + addition)
tap('  const int wd = roi_in->width, ht = roi_in->height;', '  const char *selected = getenv("LX_TRACE_PIXEL");\n  trace_pixel = selected ? strtoull(selected, NULL, 10) : (size_t)-1;')
tap('  for(int e = 0; e < d->exposure_fusion + 1; e++)\n  {', '    trace_exposure = e;')
tap('    compute_features(col[0], wd, ht);', '    trace_stage("features", e, 0, col[0], wd, ht);')
body = body.replace('    // compute features','    trace_stage("curve", e, 0, col[0], wd, ht);\n    // compute features',1)
tap('    gauss_reduce(col[0], col[1], out, w, h);','    trace_stage("laplacian", e, 0, out, w, h);')
tap('      col[0][k + 3] *= .1f + sqrtf(out[k] * out[k] + out[k + 1] * out[k + 1] + out[k + 2] * out[k + 2]);','    trace_stage("weight", e, 0, col[0], wd, ht);')
tap('      gauss_reduce(col[k - 1], col[k], 0, w, h);','      trace_stage("gaussian", e, k, col[k], (w-1)/2+1, (h-1)/2+1);')
tap('        gauss_expand(col[k + 1], out, w, h);','      if(k != num_levels - 1) trace_stage("expanded", e, k, out, w, h);')
tap('      gauss_expand(comb[k + 1], out, w, h);','      trace_stage("reconstruction_up", -1, k, out, w, h);')
tap('        comb[k][x + 3] += col[k][x + 3];\n      }','      trace_stage("combined", e, k, comb[k], w, h);')
tap('        for(int c = 0; c < 3; c++) comb[k][i + c] /= comb[k][i + 3];','    trace_stage("normalized", -1, k, comb[k], w, h);')
s = s[:start] + body + s[end:]
trace = cref / 'trace_basecurve.c'
trace.write_text(s,encoding='utf-8')
tu = cref / 'trace_tu.c'
tu.write_text(Path(entry['file']).read_text(encoding='utf-8').replace(source.as_posix(),trace.as_posix()),encoding='utf-8')
trace_args = args.copy()
trace_args[trace_args.index('-o') + 1] = str(cref / 'trace.obj')
trace_args[-1] = str(tu)
run(trace_args)
run([args[0], '-shared', '-o', cref / 'trace.dll', cref / 'trace.obj'] + libs)
