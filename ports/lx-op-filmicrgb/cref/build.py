"""Rebuild the exact shipped filmicrgb translation unit and expose GCC lowering."""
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
             if e['file'].endswith('/introspection_filmicrgb.c'))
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
idx = next(i for i, line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libfilmicrgb.dll:'))
libs = next(line.split(' = ', 1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0], '-shared', '-o', cref / 'real.dll', obj] + libs)

flags = [a for a in args[:args.index('-include')] if a not in ('-Werror', '-Wfatal-errors')]
run(flags + [cref / 'driver.c', '-o', cref / 'driver.exe', '-lintl', '-llcms2'])
# Instrument a copied TU. Only the selected pixel and scale boundaries are sampled.
source = root / 'spikes/s4_dt_build/src/src/iop/filmicrgb.c'
s = source.read_text(encoding='utf-8')
needle = 'static inline void norm_tone_mapping_v4('
# Put declarations before the SIMD declaration, preserving its attachment.
start = s.index('DT_OMP_DECLARE_SIMD', s.index('static int filmic_v4_prepare_matrices'))
s = s[:start] + '''__declspec(dllexport) volatile float trace_values[128][4];
__declspec(dllexport) size_t trace_pixel = 0;
static int trace_active;
static void trace_store(int stage, const float *p) {
  for(int c=0;c<4;c++) trace_values[stage][c]=p[c];
}
''' + s[start:]
start = s.index('static inline void norm_tone_mapping_v4(')
end = s.index('static inline void filmic_chroma_v4(',start)
body = s[start:end]
body = body.replace('  // Save the ratios', '  if(trace_active) trace_values[0][0]=norm;\n  // Save the ratios',1)
body = body.replace('  // Filmic S curve on the max RGB', '  if(trace_active) trace_values[0][1]=norm;\n  // Filmic S curve on the max RGB',1)
body = body.replace('  // Restore RGB', '  if(trace_active) trace_values[0][2]=norm;\n  // Restore RGB',1)
body = body.replace('//  for_each_channel(c,aligned(mapped))','  if(trace_active) trace_store(1,mapped);\n//  for_each_channel(c,aligned(mapped))',1)
body = body.replace('  for_each_channel(c,aligned(mapped))\n  {\n    // individual', '  if(trace_active) trace_store(2,mapped);\n  for_each_channel(c,aligned(mapped))\n  {\n    // individual',1)
s = s[:start] + body + s[end:]
start = s.index('static inline void filmic_v5(')
end = s.index('static inline void display_mask(',start)
body = s[start:end]
body = body.replace('DT_OMP_FOR()', 'DT_OMP_FOR(shared(trace_pixel, trace_active, trace_values))',1)
body = body.replace('    RGB_tone_mapping_v4(', '    trace_active = (k == 4*trace_pixel);\n    RGB_tone_mapping_v4(',1)
body = body.replace('    // Mix max RGB', '    if(trace_active) { trace_store(3,naive_rgb); trace_store(4,max_rgb); }\n    // Mix max RGB',1)
body = body.replace('    // Save Ych', '    if(trace_active) trace_store(5,pix_out);\n    // Save Ych',1)
body = body.replace('    Ych_final[1] = fminf', '    if(trace_active) { trace_store(6,Ych_original); trace_store(7,Ych_final); }\n    Ych_final[1] = fminf',1)
s = s[:start] + body + s[end:]
# Reconstruction taps are outside the completed OpenMP regions.
# The declarations must precede reconstruct_highlights as well.
start = s.index('__declspec(dllexport) volatile float trace_values')
end = s.index('DT_OMP_DECLARE_SIMD',start)
declarations = s[start:end]
s = s[:start] + s[end:]
start = s.index('static inline gboolean reconstruct_highlights(') if 'static inline gboolean reconstruct_highlights(' in s else s.index('static gboolean reconstruct_highlights(')
s = s[:start] + declarations + s[start:]
start = s.index('reconstruct_highlights(',start+len(declarations))
end = s.index('static inline void filmic_split_v1(',start)
body = s[start:end]
body = body.replace('    // Reconstruct clipped parts','    if(trace_pixel < pts) {\n      const size_t k=4*trace_pixel;\n      trace_store(8+variant*50+s*5, LF+k); trace_store(9+variant*50+s*5, HF+k); trace_store(10+variant*50+s*5, HF_RGB+k);\n      trace_values[11+variant*50+s*5][0]=mask[trace_pixel];\n    }\n    // Reconstruct clipped parts',1)
marker = '                               gamma, gamma_comp, beta, beta_comp, delta, s, scales);\n  }'
assert marker in body
body = body.replace(marker, marker[:-3]+'    if(trace_pixel < pts) trace_store(12+variant*50+s*5,reconstructed+4*trace_pixel);\n  }',1)
s = s[:start] + body + s[end:]
trace = cref / 'trace_filmicrgb.c'
trace.write_text(s,encoding='utf-8')
tu = cref / 'trace_tu.c'
tu.write_text(Path(entry['file']).read_text(encoding='utf-8').replace(source.as_posix(),trace.as_posix()),encoding='utf-8')
trace_args = args.copy()
trace_args[trace_args.index('-o') + 1] = str(cref / 'trace.obj')
trace_args[-1] = str(tu)
run(trace_args)
run([args[0], '-shared', '-Wl,--export-all-symbols', '-o', cref / 'trace.dll', cref / 'trace.obj'] + libs)


