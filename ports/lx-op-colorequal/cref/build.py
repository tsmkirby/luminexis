import os, subprocess, json, pathlib, hashlib
root=pathlib.Path(__file__).resolve().parents[3]
d=pathlib.Path(__file__).resolve().parent
b=root/'spikes/s4_dt_build/build'
env=dict(os.environ,PATH=r'C:\msys64\ucrt64\bin;'+str(b/'bin')+';'+os.environ['PATH'],OMP_NUM_THREADS='32')
entry=next(x for x in json.loads((b/'compile_commands.json').read_text()) if x['file'].endswith('/introspection_colorequal.c'))
args=entry['command'].split()
def run(args): subprocess.run([str(x) for x in args],cwd=b,env=env,check=True)
obj=d/'real.obj'
args[args.index('-o')+1]=str(obj)
run(args+['-fdump-tree-optimized='+str(d/'real.gimple')])
for path,name in [(entry['output'],'shipped'),(obj,'real')]:
    dst=d/(name+'.text')
    run([r'C:\msys64\ucrt64\bin\objcopy.exe','-O','binary','-j','.text',path,dst])
    print(name,len(dst.read_bytes()),hashlib.sha256(dst.read_bytes()).hexdigest())
assert (d/'real.text').read_bytes()==(d/'shipped.text').read_bytes()
# Gaussian lives in libdarktable, so independently rebuild its exact TU too.
gaussian=next(x for x in json.loads((b/'compile_commands.json').read_text()) if x['file'].endswith('/gaussian.c'))
gauss_args=gaussian['command'].split()
gauss_args[gauss_args.index('-o')+1]=str(d/'gaussian.obj')
run(gauss_args+['-fdump-tree-optimized='+str(d/'gaussian.gimple')])
for path,label in [(gaussian['output'],'shipped'),(d/'gaussian.obj','real')]:
    dst=d/('gaussian.'+label+'.text')
    run([r'C:\msys64\ucrt64\bin\objcopy.exe','-O','binary','-j','.text',path,dst])
    print('gaussian',label,len(dst.read_bytes()),hashlib.sha256(dst.read_bytes()).hexdigest())
assert (d/'gaussian.real.text').read_bytes()==(d/'gaussian.shipped.text').read_bytes()
# Link the original compiler output against the same CMake libraries.
lines=(b/'build.ninja').read_text().splitlines()
idx=next(i for i,line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libcolorequal.dll:'))
libs=next(line.split(' = ',1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0],'-shared','-o',d/'real.dll',obj]+libs)
flags=args[:args.index('-o')]
flags=[flag for flag in flags if flag not in ('-Werror','-Wfatal-errors')]
# Avoid the forced module headers for the stand-alone driver.
flags=flags[:flags.index('-include')]
run(flags+[d/'driver.c','-o',d/'driver.exe','-lintl'])


import struct
fixtures=root/'ports/fixtures/colorequal'
profile=json.loads((fixtures.parent/'work_profile_rec2020.json').read_text())['profiles']['lin_rec2020']
# Each padded matrix is 4x4.
matrices=b''.join(b''.join(struct.pack('<4I',*[int(x['bits'],16) for x in row],0) for row in profile[key])+bytes(16) for key in ('matrix_in','matrix_out'))
for meta in sorted(fixtures.glob('*.json')):
    v=json.loads(meta.read_text()); p=v['params']; stem=meta.stem
    scalars=('threshold','smoothing_hue','contrast','white_level','chroma_size','param_size')
    colours=('red','orange','yellow','green','cyan','blue','lavender','magenta')
    nodes=[p[f'{prefix}_{colour}'] for prefix in ('sat','hue','bright') for colour in colours]
    params=struct.pack('<6fi25f',*(p[key] for key in scalars),int(p['use_filter']),*nodes,p['hue_shift'])
    snapshot=d/(stem+'.params'); snapshot.write_bytes(params+matrices)
    dst=d/(stem+'.real.out'); scale=v['fit']/(5976 if v['image']=='leica_m10' else 6064)
    run([d/'driver.exe',d/'real.dll',meta.with_suffix('.in.f32'),snapshot,dst,v['w'],v['h'],scale])
    actual=dst.read_bytes(); expected=meta.with_suffix('.out.f32').read_bytes(); lut=meta.with_suffix('.lut.f32').read_bytes()
    n=sum(a!=b for a,b in zip(struct.iter_unpack('<I',actual[:len(expected)]),struct.iter_unpack('<I',expected)))
    print(stem,'pixel differing lanes',n,'LUT exact',actual[len(expected):len(expected)+len(lut)]==lut,flush=True)
    assert actual[:len(expected)]==expected,stem
    assert actual[len(expected):len(expected)+len(lut)]==lut,stem

source=root/'spikes/s4_dt_build/src/src/iop/colorequal.c'
s=source.read_text()
# Trace only between complete parallel regions, preserving their lowering.
start=s.index('void process('); end=s.index('\nvoid process_cl',start) if '\nvoid process_cl' in s[start:] else s.index('\nint process_cl',start)
body=s[start:end]
taps=[('  dt_gaussian_mean_blur(saturation, width, height, 1, sat_sigma);',0,'UV, 2*npixels, Lscharr, npixels, saturation, npixels'),('  // STEP 3 :',1,'UV, 2*npixels, Lscharr, npixels, saturation, npixels'),('  if(d->use_filter && !run_fast)\n  {\n    // blur',2,'out, 4*npixels, corrections, 2*npixels, b_corrections, npixels, Lscharr, npixels'),('  if(mask_mode == 0)',3,'out, 4*npixels, corrections, 2*npixels, b_corrections, npixels, Lscharr, npixels')]
for marker,stage,values in taps:
    assert body.count(marker)==1,marker
    parts=values.split(', '); offset=0; code=''
    for name,count in zip(parts[::2],parts[1::2]):
        code+=f'  memcpy(trace_stages[{stage}]+{offset}*npixels,{name},({count})*sizeof(float));\n'
        offset+=int(count.split('*')[0]) if '*' in count else 1
    body=body.replace(marker,code+marker,1)
trace=d/'trace_colorequal.c'; trace.write_text(s[:start]+'__declspec(dllexport) float trace_stages[4][8*512*512];\n'+body+s[end:])
tu=d/'trace_tu.c'; tu.write_text(pathlib.Path(entry['file']).read_text().replace(source.as_posix(),trace.as_posix()))
trace_args=args.copy(); trace_args[trace_args.index('-o')+1]=str(d/'trace.obj'); trace_args[-1]=str(tu)
run(trace_args); run([args[0],'-shared','-Wl,--export-all-symbols','-o',d/'trace.dll',d/'trace.obj']+libs)
for meta in sorted(fixtures.glob('*.json')):
    v=json.loads(meta.read_text()); stem=meta.stem; dst=d/(stem+'.trace.out'); scale=v['fit']/(5976 if v['image']=='leica_m10' else 6064)
    run([d/'driver.exe',d/'trace.dll',meta.with_suffix('.in.f32'),d/(stem+'.params'),dst,v['w'],v['h'],scale])
    a=dst.read_bytes(); e=(d/(stem+'.real.out')).read_bytes()
    print(stem,'trace replay exact',a[:len(e)]==e,flush=True)
    assert a[:len(e)]==e,stem
